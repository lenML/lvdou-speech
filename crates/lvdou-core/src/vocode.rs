//! Zero-parameter DSP vocoder matching the reference LVD2 implementation.

use std::f64::consts::PI;

use crate::fft::{Fft, BIN_COUNT, FFT_SIZE};
use crate::model::Model;
use crate::rng::Rng;

const SAMPLE_RATE: usize = 24_000;
const HOP: usize = 256;
const SUB: usize = 128;
const WINDOW: usize = 512;

fn interpolation_table(k: usize) -> (Vec<usize>, Vec<f32>) {
    let mut indices = vec![0usize; BIN_COUNT];
    let mut weights = vec![0.0f32; BIN_COUNT];
    let top = 2595.0 * (1.0 + (SAMPLE_RATE / 2) as f64 / 700.0).log10();
    let hz = |index: usize| -> f64 {
        700.0 * (10.0f64.powf(top * index as f64 / (k - 1) as f64 / 2595.0) - 1.0)
    };
    let mut upper = 1usize;
    for bin in 0..BIN_COUNT {
        let frequency = bin as f64 * SAMPLE_RATE as f64 / FFT_SIZE as f64;
        while upper < k - 1 && hz(upper) <= frequency {
            upper += 1;
        }
        let lower_hz = hz(upper - 1);
        let upper_hz = hz(upper);
        let weight = ((frequency - lower_hz) / (upper_hz - lower_hz)).clamp(0.0, 1.0);
        indices[bin] = upper - 1;
        weights[bin] = weight as f32;
    }
    (indices, weights)
}

pub(crate) struct Vocoded {
    pub harmonic: Vec<f32>,
    pub noise: Vec<f32>,
}

pub(crate) fn vocode(
    model: &Model,
    lf0: &[f32],
    envelope: &[f32],
    frames: usize,
    seed: u32,
    tract: Option<&[f32]>,
) -> Vocoded {
    let kh = model.config.kh;
    let kn = model.config.kn;
    let kp = model.config.kp;
    let phase = &model.phase;
    let nmod = &model.nmod;
    let bands = kh + kn + kp;
    let samples = frames * HOP;
    let mut pulse = vec![0.0f32; samples];
    let mut noise_source = vec![0.0f32; samples];
    let mut f0 = vec![0.0f32; frames + 1];
    for frame in 0..frames {
        f0[frame] = 220.0f32 * lf0[frame].exp();
    }
    if frames > 0 {
        f0[frames] = f0[frames - 1];
    }

    let depth = 0.9 / (1.0 + (-(nmod[0] as f64)).exp());
    let offset = nmod[1] as f64;
    let mut rng = Rng::new(seed);
    let mut phase0 = 0.0f64;
    for frame in 0..frames {
        let start_f0 = f0[frame] as f64;
        let delta_f0 = f0[frame + 1] as f64 - start_f0;
        for sample in 0..HOP {
            let sample_f = sample as f64;
            let hop_f = HOP as f64;
            let mut phase = phase0
                + (start_f0 * sample_f + delta_f0 * sample_f * (sample_f - 1.0) / (2.0 * hop_f))
                    / SAMPLE_RATE as f64;
            phase -= phase.floor();
            let harmonic_count =
                0.48 * SAMPLE_RATE as f64 / (start_f0 + delta_f0 * sample_f / hop_f);
            let harmonic_floor = harmonic_count.floor();
            let centered = if phase > 0.5 { phase - 1.0 } else { phase };
            let sine = 2.0 * (PI * centered).sin();
            let bandlimited = if sine.abs() < 1e-4 {
                harmonic_floor
            } else {
                (2.0 * PI * (harmonic_floor + 0.5) * centered).sin() / sine - 0.5
            };
            let value = (bandlimited
                + (harmonic_count - harmonic_floor)
                    * (2.0 * PI * (harmonic_floor + 1.0) * centered).cos())
                * (2.0 / harmonic_count).sqrt();
            let output = frame * HOP + sample;
            pulse[output] = value as f32;
            let noise = rng.gaussian() as f64;
            noise_source[output] =
                (noise * (1.0 + depth * (2.0 * PI * phase + offset).cos())) as f32;
        }
        phase0 +=
            (start_f0 * HOP as f64 + delta_f0 * (HOP as f64 - 1.0) / 2.0) / SAMPLE_RATE as f64;
        phase0 -= phase0.floor();
    }

    let (harmonic_indices, harmonic_weights) = interpolation_table(kh);
    let (noise_indices, noise_weights) = interpolation_table(kn);
    let mut global_phase = vec![0.0f32; BIN_COUNT];
    for (bin, slot) in global_phase.iter_mut().enumerate() {
        let mut sum = 0.0f64;
        for order in 1..=16 {
            sum += phase[order - 1] as f64
                * (order as f64 * PI * bin as f64 / (FFT_SIZE / 2) as f64).sin()
                / (1.0 + order as f64 / 4.0);
        }
        *slot = sum as f32;
    }
    let mut frame_phase = vec![0.0f32; kp * BIN_COUNT];
    for order in 1..=kp {
        for bin in 0..BIN_COUNT {
            frame_phase[(order - 1) * BIN_COUNT + bin] =
                ((order as f64 * PI * bin as f64 / (FFT_SIZE / 2) as f64).sin()
                    / (1.0 + order as f64 / 4.0)) as f32;
        }
    }
    let mut window = vec![0.0f32; WINDOW];
    for (index, slot) in window.iter_mut().enumerate() {
        *slot = (0.25 - 0.25 * (2.0 * PI * index as f64 / WINDOW as f64).cos()) as f32;
    }

    let mut harmonic_output = vec![0.0f32; samples];
    let mut noise_output = vec![0.0f32; samples];
    let fft = Fft::new();
    let mut frame_values = vec![0.0f32; bands];
    let mut log_harmonic = vec![0.0f32; BIN_COUNT];
    let mut log_noise = vec![0.0f32; BIN_COUNT];
    let mut warped_harmonic = vec![0.0f32; BIN_COUNT];
    let mut warped_noise = vec![0.0f32; BIN_COUNT];
    let mut extra_phase = vec![0.0f32; BIN_COUNT];
    let mut real = vec![0.0f32; FFT_SIZE];
    let mut imaginary = vec![0.0f32; FFT_SIZE];
    let mut source_real = vec![0.0f32; FFT_SIZE];
    let mut source_imag = vec![0.0f32; FFT_SIZE];
    let mut output_real = vec![0.0f32; FFT_SIZE];
    let mut output_imag = vec![0.0f32; FFT_SIZE];

    for step in 0..=2 * frames {
        let base = if step == 0 {
            -1i32
        } else {
            ((step - 1) >> 1) as i32
        };
        let weight = if step & 1 == 1 { 0.0f32 } else { 0.5f32 };
        let lower = base.clamp(0, frames as i32 - 1) as usize;
        let upper = (base + 1).clamp(0, frames as i32 - 1) as usize;
        for band in 0..bands {
            frame_values[band] = envelope[lower * bands + band] * (1.0 - weight)
                + envelope[upper * bands + band] * weight;
        }
        for bin in 0..BIN_COUNT {
            let lower_index = harmonic_indices[bin];
            log_harmonic[bin] = frame_values[lower_index] * (1.0 - harmonic_weights[bin])
                + frame_values[lower_index + 1] * harmonic_weights[bin];
            let noise_index = kh + noise_indices[bin];
            log_noise[bin] = frame_values[noise_index] * (1.0 - noise_weights[bin])
                + frame_values[noise_index + 1] * noise_weights[bin];
        }
        if let Some(tract) = tract {
            let factor = (tract[lower] * (1.0 - weight) + tract[upper] * weight).clamp(0.25, 4.0);
            if (factor - 1.0).abs() > f32::EPSILON {
                for bin in 0..BIN_COUNT {
                    let position = (bin as f32 / factor).min(BIN_COUNT as f32 - 1.001);
                    let index = position.floor() as usize;
                    let fraction = position - index as f32;
                    warped_harmonic[bin] =
                        log_harmonic[index] * (1.0 - fraction) + log_harmonic[index + 1] * fraction;
                    warped_noise[bin] =
                        log_noise[index] * (1.0 - fraction) + log_noise[index + 1] * fraction;
                }
                log_harmonic.copy_from_slice(&warped_harmonic);
                log_noise.copy_from_slice(&warped_noise);
            }
        }
        extra_phase.copy_from_slice(&global_phase);
        let frame_offset = kh + kn;
        for order in 0..kp {
            for bin in 0..BIN_COUNT {
                extra_phase[bin] +=
                    frame_values[frame_offset + order] * frame_phase[order * BIN_COUNT + bin];
            }
        }

        for bin in 0..FFT_SIZE {
            let folded = if bin < BIN_COUNT { bin } else { FFT_SIZE - bin };
            real[bin] = log_harmonic[folded] / FFT_SIZE as f32;
            imaginary[bin] = log_noise[folded] / FFT_SIZE as f32;
        }
        fft.forward(&mut real, &mut imaginary);
        for bin in 1..FFT_SIZE / 2 {
            real[bin] *= 2.0;
            imaginary[bin] *= 2.0;
            real[FFT_SIZE - bin] = 0.0;
            imaginary[FFT_SIZE - bin] = 0.0;
        }
        fft.forward(&mut real, &mut imaginary);

        for index in 0..FFT_SIZE {
            let source_index = step as isize * SUB as isize - 2 * SUB as isize + index as isize;
            let valid = index < WINDOW && source_index >= 0 && source_index < samples as isize;
            if valid {
                let source = source_index as usize;
                source_real[index] = pulse[source] * window[index];
                source_imag[index] = noise_source[source] * window[index];
            } else {
                source_real[index] = 0.0;
                source_imag[index] = 0.0;
            }
        }
        fft.forward(&mut source_real, &mut source_imag);

        for bin in 0..BIN_COUNT {
            let mirrored = (FFT_SIZE - bin) & (FFT_SIZE - 1);
            let phase_h = 0.5 * (imaginary[bin] - imaginary[mirrored]) + extra_phase[bin];
            let phase_n = -0.5 * (real[bin] - real[mirrored]);
            let a_real = 0.5 * (source_real[bin] + source_real[mirrored]);
            let a_imag = 0.5 * (source_imag[bin] - source_imag[mirrored]);
            let b_real = 0.5 * (source_imag[bin] + source_imag[mirrored]);
            let b_imag = -0.5 * (source_real[bin] - source_real[mirrored]);
            let harmonic_gain = log_harmonic[bin].clamp(-14.0, 6.0).exp();
            let noise_gain = log_noise[bin].clamp(-14.0, 6.0).exp();
            let h_filter_real = harmonic_gain * phase_h.cos();
            let h_filter_imag = harmonic_gain * phase_h.sin();
            let n_filter_real = noise_gain * phase_n.cos();
            let n_filter_imag = noise_gain * phase_n.sin();
            let h_real = a_real * h_filter_real - a_imag * h_filter_imag;
            let mut h_imag = a_real * h_filter_imag + a_imag * h_filter_real;
            let n_real = b_real * n_filter_real - b_imag * n_filter_imag;
            let mut n_imag = b_real * n_filter_imag + b_imag * n_filter_real;
            if bin == 0 || bin == FFT_SIZE / 2 {
                h_imag = 0.0;
                n_imag = 0.0;
            }
            output_real[bin] = (h_real - n_imag) / FFT_SIZE as f32;
            output_imag[bin] = -(h_imag + n_real) / FFT_SIZE as f32;
            if bin != 0 && bin < FFT_SIZE / 2 {
                output_real[FFT_SIZE - bin] = (h_real + n_imag) / FFT_SIZE as f32;
                output_imag[FFT_SIZE - bin] = (h_imag - n_real) / FFT_SIZE as f32;
            }
        }
        fft.forward(&mut output_real, &mut output_imag);
        for index in 0..FFT_SIZE {
            let target = step as isize * SUB as isize - 2 * SUB as isize + index as isize;
            if target >= 0 && target < samples as isize {
                let target = target as usize;
                harmonic_output[target] += output_real[index];
                noise_output[target] -= output_imag[index];
            }
        }
    }

    Vocoded {
        harmonic: harmonic_output,
        noise: noise_output,
    }
}
