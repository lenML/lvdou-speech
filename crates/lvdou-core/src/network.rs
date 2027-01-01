//! Block network and pitch/render stages for LVD2.

use crate::frontend::Input;
use crate::model::{Block, Model};
use crate::{Error, Result};

#[inline]
pub(crate) fn dot(left: &[f32], right: &[f32]) -> f32 {
    let length = left.len().min(right.len());
    let mut s0 = 0.0f32;
    let mut s1 = 0.0f32;
    let mut s2 = 0.0f32;
    let mut s3 = 0.0f32;
    let mut index = 0usize;
    while index + 4 <= length {
        s0 += left[index] * right[index];
        s1 += left[index + 1] * right[index + 1];
        s2 += left[index + 2] * right[index + 2];
        s3 += left[index + 3] * right[index + 3];
        index += 4;
    }
    while index < length {
        s0 += left[index] * right[index];
        index += 1;
    }
    s0 + s1 + s2 + s3
}

pub(crate) fn run_block(
    block: &Block,
    data: &mut [f32],
    frames: usize,
    channels: usize,
    hidden: usize,
    kernel: usize,
    dilation: usize,
) {
    if frames == 0 {
        return;
    }
    let mut normalized = vec![0.0f32; frames * channels];
    let half = kernel / 2;
    for frame in 0..frames {
        let output_offset = frame * channels;
        for j in 0..kernel {
            let source = frame as isize + (j as isize - half as isize) * dilation as isize;
            if source < 0 || source >= frames as isize {
                continue;
            }
            let source_offset = source as usize * channels;
            for channel in 0..channels {
                normalized[output_offset + channel] +=
                    block.depthwise[channel * kernel + j] * data[source_offset + channel];
            }
        }
        let mut energy = 0.0f64;
        for channel in 0..channels {
            let value = normalized[output_offset + channel] as f64;
            energy += value * value;
        }
        let scale = (1.0 / (energy / channels as f64 + 1e-5).sqrt()) as f32;
        for channel in 0..channels {
            normalized[output_offset + channel] =
                normalized[output_offset + channel] * scale * block.gain[channel]
                    + block.bias[channel];
        }
    }

    let mut hidden_values = vec![0.0f32; hidden];
    for frame in 0..frames {
        let normalized_offset = frame * channels;
        for unit in 0..hidden {
            let value = dot(
                &block.w1[unit * channels..(unit + 1) * channels],
                &normalized[normalized_offset..normalized_offset + channels],
            ) + block.w1_bias[unit];
            hidden_values[unit] = if value > 0.0 { value } else { 0.0 };
        }
        let output_offset = frame * channels;
        for channel in 0..channels {
            data[output_offset + channel] += dot(
                &block.w2[channel * hidden..(channel + 1) * hidden],
                &hidden_values,
            );
        }
    }
}

pub(crate) struct Planned {
    pub x: Vec<f32>,
    pub durations: Vec<usize>,
    pub frames: usize,
}

#[derive(Clone)]
pub(crate) struct Pitched {
    pub lf0: Vec<f32>,
    pub timbre_lf0: Vec<f32>,
    pub tract: Vec<f32>,
    pub positions: Vec<f32>,
    pub phoneme_indices: Vec<usize>,
}

pub(crate) fn plan(model: &Model, input: &Input, speed: f32) -> Result<Planned> {
    if !speed.is_finite() || !(0.25..=4.0).contains(&speed) {
        return Err(Error::InvalidInput(
            "speed must be finite and between 0.25 and 4.0".into(),
        ));
    }
    if input.tokens.is_empty() {
        return Err(Error::InvalidInput(
            "pinyin contains no synthesizable syllables".into(),
        ));
    }
    if input.tokens.len() > 4096 {
        return Err(Error::InvalidInput(
            "pinyin input is too long for a single synthesis request".into(),
        ));
    }
    let config = &model.config;
    let length = input.tokens.len();
    let channels = config.d;
    let mut x = vec![0.0f32; length * channels];
    for index in 0..length {
        let previous_break = if index == 0 {
            4
        } else {
            input.breaks[index - 1]
        };
        let phrase = &model.e_ph[input.ids[index] * channels..(input.ids[index] + 1) * channels];
        let tone =
            &model.e_tone[input.tones[index] * channels..(input.tones[index] + 1) * channels];
        let break_embedding =
            &model.e_brk[input.breaks[index] * channels..(input.breaks[index] + 1) * channels];
        let previous_embedding =
            &model.e_prev[previous_break * channels..(previous_break + 1) * channels];
        for channel in 0..channels {
            x[index * channels + channel] = phrase[channel]
                + tone[channel]
                + break_embedding[channel]
                + previous_embedding[channel];
        }
    }

    for (layer, block) in model.blocks.iter().take(config.enc).enumerate() {
        run_block(
            block,
            &mut x,
            length,
            config.d,
            config.h,
            config.k_enc,
            1 + layer % 3,
        );
    }

    let mut lengths = vec![0.0f32; length];
    for index in 0..length {
        let row = &x[index * channels..(index + 1) * channels];
        lengths[index] = (dot(&model.dur_w, row) + model.dur_b[0]).exp_m1();
    }

    let mut durations = Vec::with_capacity(length);
    let mut accumulator = 0.0f64;
    let mut previous_end = 0usize;
    for value in lengths {
        let scaled = value as f64 / speed as f64;
        accumulator += if scaled < 1.0 { 1.0 } else { scaled };
        let end = (accumulator + 0.5).floor() as usize;
        durations.push(end.saturating_sub(previous_end).max(1));
        previous_end = end;
    }
    let frames = durations.iter().sum();
    if frames > 250_000 {
        return Err(Error::InvalidInput(
            "synthesized duration is too long for a single request".into(),
        ));
    }
    Ok(Planned {
        x,
        durations,
        frames,
    })
}

pub(crate) fn pitch(model: &Model, planned: &Planned) -> Result<Pitched> {
    let config = &model.config;
    let frames = planned.frames;
    let mut positions = vec![0.0f32; frames * 5];
    let mut phoneme_indices = vec![0usize; frames];
    let mut frame = 0usize;
    for (index, &duration) in planned.durations.iter().enumerate() {
        let duration = duration.max(1);
        for offset in 0..duration {
            let edge = offset.min(duration - 1 - offset).min(8) as f32 / 8.0;
            let relative = (offset as f32 + 0.5) / duration as f32;
            let position = &mut positions[frame * 5..frame * 5 + 5];
            position[0] = relative;
            position[1] = 1.0 - relative;
            position[2] = (duration as f32).ln_1p() * 0.25;
            position[3] = edge;
            phoneme_indices[frame] = index;
            frame += 1;
        }
    }

    let mut u = vec![0.0f32; frames * config.dp];
    for frame in 0..frames {
        let source = phoneme_indices[frame];
        for unit in 0..config.dp {
            let input = dot(
                &model.p_in[unit * config.d..(unit + 1) * config.d],
                &planned.x[source * config.d..(source + 1) * config.d],
            );
            let position = dot(
                &model.p_pos[unit * 4..(unit + 1) * 4],
                &positions[frame * 5..frame * 5 + 4],
            );
            u[frame * config.dp + unit] = input + position;
        }
    }
    for layer in 0..config.pit {
        run_block(
            &model.blocks[config.enc + layer],
            &mut u,
            frames,
            config.dp,
            config.dp * 2,
            config.k_dec,
            1 << (layer % 3),
        );
    }

    let mut lf0 = vec![0.0f32; frames];
    for frame in 0..frames {
        lf0[frame] =
            dot(&model.p_out, &u[frame * config.dp..(frame + 1) * config.dp]) + model.p_b[0];
    }
    Ok(Pitched {
        timbre_lf0: lf0.clone(),
        lf0,
        tract: vec![1.0; frames],
        positions,
        phoneme_indices,
    })
}

pub(crate) fn render(model: &Model, planned: &Planned, pitched: &Pitched) -> Result<Vec<f32>> {
    let config = &model.config;
    let frames = planned.frames;
    let channels = config.d;
    let bands = config.kh + config.kn + config.kp;
    let mut positions = pitched.positions.clone();
    for frame in 0..frames {
        positions[frame * 5 + 4] = pitched.timbre_lf0[frame] * 2.0;
    }
    let mut y = vec![0.0f32; frames * channels];
    for frame in 0..frames {
        let source = pitched.phoneme_indices[frame];
        for channel in 0..channels {
            y[frame * channels + channel] = planned.x[source * channels + channel]
                + dot(
                    &model.d_pos[channel * 5..(channel + 1) * 5],
                    &positions[frame * 5..frame * 5 + 5],
                );
        }
    }
    for layer in 0..config.dec {
        run_block(
            &model.blocks[config.enc + config.pit + layer],
            &mut y,
            frames,
            config.d,
            config.h,
            config.k_dec,
            1 << (layer % 3),
        );
    }
    let mut envelope = vec![0.0f32; frames * bands];
    for frame in 0..frames {
        for band in 0..bands {
            envelope[frame * bands + band] = dot(
                &model.out[band * channels..(band + 1) * channels],
                &y[frame * channels..(frame + 1) * channels],
            ) + model.out_b[band];
        }
    }
    Ok(envelope)
}
