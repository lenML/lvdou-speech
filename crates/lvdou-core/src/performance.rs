//! Tunable, staged synthesis for voice styles, singing, and rap.

use crate::frontend::{parse_pinyin, Input, Token, ID_EOS, ID_PAU};
use crate::network::{self, Pitched, Planned};
use crate::vocode;
use crate::{Audio, Error, Model, Result, HOP, SAMPLE_RATE};

const INITIAL_START: usize = 8;
const INITIAL_END: usize = 28;
const FINAL_START: usize = 29;
const ERHUA_FINAL: usize = 35;
const LEAD_FRAMES: f32 = 24.0;
const MAX_FRAMES: usize = 250_000;
const SEMITONE: f32 = std::f32::consts::LN_2 / 12.0;
const SINGING_VIBRATO: f32 = 0.28;

fn frames_per_second() -> f32 {
    SAMPLE_RATE as f32 / HOP as f32
}

fn minimum_lf0() -> f32 {
    (55.0f32 / 220.0).ln()
}

fn maximum_lf0() -> f32 {
    (1000.0f32 / 220.0).ln()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePreset {
    Lvdou,
    Robot,
    Child,
    Uncle,
    Elf,
    Drama,
    Cold,
    Crowd,
}

impl VoicePreset {
    pub fn style(self) -> VoiceStyle {
        match self {
            Self::Lvdou => VoiceStyle::default(),
            Self::Robot => VoiceStyle {
                range: 0.0,
                ..VoiceStyle::default()
            },
            Self::Child => VoiceStyle {
                pitch: 6.5,
                tract: 1.2,
                ..VoiceStyle::default()
            },
            Self::Uncle => VoiceStyle {
                pitch: -10.0,
                tract: 0.84,
                ..VoiceStyle::default()
            },
            Self::Elf => VoiceStyle {
                pitch: 12.0,
                tract: 1.38,
                speed: 1.2,
                ..VoiceStyle::default()
            },
            Self::Drama => VoiceStyle {
                pitch: 1.0,
                range: 2.0,
                speed: 0.95,
                ..VoiceStyle::default()
            },
            Self::Cold => VoiceStyle {
                pitch: 2.0,
                shake: 1.6,
                air: 1.6,
                speed: 0.9,
                ..VoiceStyle::default()
            },
            Self::Crowd => VoiceStyle {
                crowd: 12,
                ..VoiceStyle::default()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceStyle {
    pub pitch: f32,
    pub range: f32,
    pub tract: f32,
    pub speed: f32,
    pub cord: f32,
    pub air: f32,
    pub shake: f32,
    pub crowd: u32,
}

impl Default for VoiceStyle {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            range: 1.0,
            tract: 1.0,
            speed: 1.0,
            cord: 1.0,
            air: 1.0,
            shake: 0.0,
            crowd: 1,
        }
    }
}

impl VoiceStyle {
    pub fn from_preset(preset: VoicePreset) -> Self {
        preset.style()
    }

    pub fn validate(&self) -> Result<()> {
        let values = [
            self.pitch, self.range, self.tract, self.speed, self.cord, self.air, self.shake,
        ];
        if values.iter().any(|value| !value.is_finite())
            || !(-48.0..=48.0).contains(&self.pitch)
            || !(0.0..=4.0).contains(&self.range)
            || !(0.25..=4.0).contains(&self.tract)
            || !(0.25..=4.0).contains(&self.speed)
            || !(0.0..=4.0).contains(&self.cord)
            || !(0.0..=4.0).contains(&self.air)
            || !(0.0..=24.0).contains(&self.shake)
            || !(1..=32).contains(&self.crowd)
        {
            return Err(Error::InvalidInput(
                "voice parameters are outside their supported ranges".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MusicalNote {
    pub midi: f32,
    pub beats: f32,
}

impl MusicalNote {
    pub const fn new(midi: f32, beats: f32) -> Self {
        Self { midi, beats }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Syllable {
    pub phoneme_start: usize,
    pub phoneme_end: usize,
    pub start_frame: usize,
    pub end_frame: usize,
}

pub struct SynthesisPlan {
    pub(crate) planned: Planned,
    ids: Vec<usize>,
    tones: Vec<usize>,
}

impl SynthesisPlan {
    pub fn durations(&self) -> &[usize] {
        &self.planned.durations
    }

    pub fn frames(&self) -> usize {
        self.planned.frames
    }

    pub fn phoneme_count(&self) -> usize {
        self.planned.durations.len()
    }

    pub fn set_durations(&mut self, durations: &[usize]) -> Result<()> {
        if durations.len() != self.planned.durations.len() {
            return Err(Error::InvalidInput(
                "duration count does not match the synthesis plan".into(),
            ));
        }
        let mut frames = 0usize;
        for &duration in durations {
            if duration == 0 {
                return Err(Error::InvalidInput(
                    "every phoneme duration must be at least one frame".into(),
                ));
            }
            frames = frames.checked_add(duration).ok_or_else(|| {
                Error::InvalidInput("synthesized duration is too long for one request".into())
            })?;
        }
        if frames > MAX_FRAMES {
            return Err(Error::InvalidInput(
                "synthesized duration is too long for one request".into(),
            ));
        }
        self.planned.durations = durations.to_vec();
        self.planned.frames = frames;
        Ok(())
    }

    pub fn syllables(&self) -> Vec<Syllable> {
        syllables(&self.ids, &self.tones, &self.planned.durations)
    }

    pub fn pitch(&self, model: &Model) -> Result<PitchContour> {
        Ok(PitchContour {
            pitched: network::pitch(model, &self.planned)?,
        })
    }

    pub fn render(
        &self,
        model: &Model,
        contour: &PitchContour,
        seed: u32,
    ) -> Result<RenderedSpeech> {
        contour.validate(self.planned.frames)?;
        let envelope = network::render(model, &self.planned, &contour.pitched)?;
        let rendered = vocode::vocode(
            model,
            &contour.pitched.lf0,
            &envelope,
            self.planned.frames,
            seed,
            Some(&contour.pitched.tract),
        );
        Ok(RenderedSpeech {
            harmonic: rendered.harmonic,
            noise: rendered.noise,
            sample_rate: SAMPLE_RATE,
        })
    }
}

#[derive(Clone)]
pub struct PitchContour {
    pub(crate) pitched: Pitched,
}

impl PitchContour {
    pub fn frames(&self) -> usize {
        self.pitched.lf0.len()
    }

    pub fn lf0(&self) -> &[f32] {
        &self.pitched.lf0
    }

    pub fn lf0_mut(&mut self) -> &mut [f32] {
        &mut self.pitched.lf0
    }

    pub fn timbre_lf0(&self) -> &[f32] {
        &self.pitched.timbre_lf0
    }

    pub fn timbre_lf0_mut(&mut self) -> &mut [f32] {
        &mut self.pitched.timbre_lf0
    }

    pub fn tract(&self) -> &[f32] {
        &self.pitched.tract
    }

    pub fn tract_mut(&mut self) -> &mut [f32] {
        &mut self.pitched.tract
    }

    fn validate(&self, frames: usize) -> Result<()> {
        let valid = self.pitched.lf0.len() == frames
            && self.pitched.timbre_lf0.len() == frames
            && self.pitched.tract.len() == frames
            && self.pitched.phoneme_indices.len() == frames
            && self.pitched.positions.len() == frames * 5;
        if !valid {
            return Err(Error::InvalidInput(
                "pitch contour does not match the synthesis plan".into(),
            ));
        }
        if self.pitched.lf0.iter().any(|value| !value.is_finite())
            || self
                .pitched
                .timbre_lf0
                .iter()
                .any(|value| !value.is_finite())
            || self
                .pitched
                .tract
                .iter()
                .any(|value| !value.is_finite() || !(0.25..=4.0).contains(value))
        {
            return Err(Error::InvalidInput(
                "pitch contour contains invalid values".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderedSpeech {
    pub harmonic: Vec<f32>,
    pub noise: Vec<f32>,
    pub sample_rate: u32,
}

impl RenderedSpeech {
    pub fn into_unmixed_audio(self) -> Audio {
        let mut samples = self.harmonic;
        for (sample, noise) in samples.iter_mut().zip(self.noise) {
            *sample += noise;
        }
        Audio {
            sample_rate: self.sample_rate,
            samples,
        }
    }

    pub fn mix(self, cord: f32, air: f32) -> Result<Audio> {
        if !cord.is_finite()
            || !air.is_finite()
            || !(0.0..=4.0).contains(&cord)
            || !(0.0..=4.0).contains(&air)
        {
            return Err(Error::InvalidInput(
                "voice source gains are outside their supported ranges".into(),
            ));
        }
        Ok(Audio {
            sample_rate: self.sample_rate,
            samples: mixdown(&self.harmonic, &self.noise, cord, air),
        })
    }
}

impl Model {
    pub fn plan_synthesis(&self, input: &Input, speed: f32) -> Result<SynthesisPlan> {
        Ok(SynthesisPlan {
            planned: network::plan(self, input, speed)?,
            ids: input.ids.clone(),
            tones: input.tones.clone(),
        })
    }

    pub fn synthesize_voice(&self, pinyin: &str, voice: &VoiceStyle, seed: u32) -> Result<Audio> {
        let input = Input::from_tokens(parse_pinyin(pinyin))?;
        self.synthesize_input_voice(&input, voice, seed)
    }

    pub fn synthesize_input_voice(
        &self,
        input: &Input,
        voice: &VoiceStyle,
        seed: u32,
    ) -> Result<Audio> {
        voice.validate()?;
        if voice.crowd == 1 {
            return render_voice_once(self, input, voice, seed);
        }

        let mut lead_voice = *voice;
        lead_voice.crowd = 1;
        let first = render_voice_once(self, input, &lead_voice, seed)?;
        let extra = (SAMPLE_RATE as f32 * 0.3).round() as usize;
        let mut samples = vec![0.0f32; first.samples.len() + extra];
        add_samples(&mut samples, &first.samples, 0, 1.0);

        for member in 1..voice.crowd {
            let offset = deterministic_hash(member) * 2.0 - 1.0;
            let mut variant = lead_voice;
            variant.pitch += offset * 7.0;
            variant.tract *= 1.2f32.powf(offset);
            variant.speed *= 1.0 + (deterministic_hash(member + 40) - 0.5) * 0.04;
            variant.validate()?;
            let audio = render_voice_once(
                self,
                input,
                &variant,
                seed.wrapping_add(member.wrapping_mul(7919)),
            )?;
            let delay =
                (deterministic_hash(member + 80) * 0.07 * SAMPLE_RATE as f32).floor() as usize;
            add_samples(&mut samples, &audio.samples, delay, 0.75);
        }

        let gain = 1.5 / (voice.crowd as f32).sqrt();
        for sample in &mut samples {
            *sample = (*sample * gain).tanh();
        }
        Ok(Audio {
            sample_rate: SAMPLE_RATE,
            samples,
        })
    }

    pub fn synthesize_singing(
        &self,
        pinyin: &str,
        notes: &[MusicalNote],
        bpm: f32,
        voice: &VoiceStyle,
        seed: u32,
    ) -> Result<Audio> {
        validate_bpm(bpm)?;
        voice.validate()?;
        if voice.crowd != 1 {
            return Err(Error::InvalidInput(
                "singing currently requires crowd to be 1".into(),
            ));
        }
        if notes.is_empty() {
            return Err(Error::InvalidInput(
                "singing requires at least one note".into(),
            ));
        }
        let input = Input::from_tokens(parse_pinyin(pinyin))?;
        let syllable_count = syllables(&input.ids, &input.tones, &vec![1; input.ids.len()]).len();
        if syllable_count != notes.len() {
            return Err(Error::InvalidInput(format!(
                "singing has {syllable_count} syllables but {} notes",
                notes.len()
            )));
        }
        let onsets = singing_onsets(notes, bpm)?;
        let mut plan = self.plan_synthesis(&input, 1.0)?;
        let durations = on_beat_durations(&input, plan.durations(), &onsets)?;
        plan.set_durations(&durations)?;
        let mut contour = plan.pitch(self)?;
        tune_singing(&mut contour, notes, &onsets, voice, seed);
        plan.render(self, &contour, seed)?.mix(1.0, 1.0)
    }

    pub fn synthesize_rap<S: AsRef<str>>(
        &self,
        lines: &[S],
        bpm: f32,
        voice: &VoiceStyle,
        seed: u32,
    ) -> Result<Audio> {
        validate_bpm(bpm)?;
        voice.validate()?;
        if voice.crowd != 1 {
            return Err(Error::InvalidInput(
                "rap currently requires crowd to be 1".into(),
            ));
        }
        let (input, onsets) = rap_input_and_onsets(lines, bpm)?;
        let mut plan = self.plan_synthesis(&input, 1.0)?;
        let durations = on_beat_durations(&input, plan.durations(), &onsets)?;
        plan.set_durations(&durations)?;
        let mut contour = plan.pitch(self)?;
        let mut tuned = *voice;
        tuned.range *= 1.2;
        tuned.validate()?;
        tune_voice(&mut contour, &tuned);
        let speech = plan
            .render(self, &contour, seed)?
            .mix(tuned.cord, tuned.air)?;

        let seconds =
            LEAD_FRAMES / frames_per_second() + lines.len() as f32 * 4.0 * 60.0 / bpm + 0.9;
        let sample_count = (seconds * SAMPLE_RATE as f32).round() as usize;
        let mut samples = vec![0.0f32; sample_count];
        for (output, sample) in samples.iter_mut().zip(speech.samples) {
            *output = (sample * 0.95).tanh();
        }
        Ok(Audio {
            sample_rate: SAMPLE_RATE,
            samples,
        })
    }
}

fn render_voice_once(model: &Model, input: &Input, voice: &VoiceStyle, seed: u32) -> Result<Audio> {
    let plan = model.plan_synthesis(input, voice.speed)?;
    let mut contour = plan.pitch(model)?;
    tune_voice(&mut contour, voice);
    plan.render(model, &contour, seed)?
        .mix(voice.cord, voice.air)
}

fn tune_voice(contour: &mut PitchContour, voice: &VoiceStyle) {
    let frames = contour.frames();
    if frames == 0 {
        return;
    }
    let mean = contour.lf0().iter().map(|value| *value as f64).sum::<f64>() / frames as f64;
    let minimum = minimum_lf0();
    let maximum = maximum_lf0();
    for frame in 0..frames {
        let time = frame as f32 / frames_per_second();
        let wobble = voice.shake
            * ((time * 2.0 * std::f32::consts::PI * 8.5).sin()
                + 0.4 * (time * 2.0 * std::f32::consts::PI * 13.1).sin());
        let pitch = mean as f32
            + (contour.lf0()[frame] - mean as f32) * voice.range
            + (voice.pitch + wobble) * SEMITONE;
        contour.lf0_mut()[frame] = pitch.clamp(minimum, maximum);
        contour.tract_mut()[frame] = voice.tract;
    }
}

fn singing_onsets(notes: &[MusicalNote], bpm: f32) -> Result<Vec<f32>> {
    let beat_frames = 60.0 / bpm * frames_per_second();
    let mut onsets = Vec::with_capacity(notes.len() + 1);
    onsets.push(LEAD_FRAMES);
    for note in notes {
        if !note.midi.is_finite()
            || !(0.0..=127.0).contains(&note.midi)
            || !note.beats.is_finite()
            || note.beats <= 0.0
        {
            return Err(Error::InvalidInput(
                "each note needs a MIDI pitch from 0 to 127 and a positive beat count".into(),
            ));
        }
        let next = onsets.last().copied().unwrap_or(LEAD_FRAMES) + note.beats * beat_frames;
        if !next.is_finite() || next > MAX_FRAMES as f32 {
            return Err(Error::InvalidInput(
                "singing duration is too long for one request".into(),
            ));
        }
        onsets.push(next);
    }
    Ok(onsets)
}

fn tune_singing(
    contour: &mut PitchContour,
    notes: &[MusicalNote],
    onsets: &[f32],
    voice: &VoiceStyle,
    seed: u32,
) {
    let frames = contour.frames();
    if frames == 0 {
        return;
    }
    let robot = voice.range <= 0.0;
    let mut targets = vec![0.0f32; frames];
    let mut note_index = 0usize;
    for (frame, target) in targets.iter_mut().enumerate() {
        while note_index + 1 < notes.len() && frame as f32 >= onsets[note_index + 1] - 4.0 {
            note_index += 1;
        }
        *target = notes[note_index].midi + voice.pitch;
    }

    let minimum = minimum_lf0();
    let maximum = maximum_lf0();
    for frame in 0..frames {
        let mut smoothed = 0.0f32;
        let mut weight = 0.0f32;
        for offset in -4i32..=4 {
            let gain = if robot {
                if offset == 0 {
                    1.0
                } else {
                    0.0
                }
            } else {
                1.0 + (std::f32::consts::PI * offset as f32 / 5.0).cos()
            };
            let index = (frame as i32 + offset).clamp(0, frames as i32 - 1) as usize;
            smoothed += targets[index] * gain;
            weight += gain;
        }
        let note_index = onsets[..onsets.len() - 1]
            .partition_point(|onset| *onset <= frame as f32)
            .saturating_sub(1)
            .min(notes.len() - 1);
        let vibrato_depth = if robot {
            0.0
        } else {
            let delayed = if notes[note_index].beats >= 1.5 {
                ((frame as f32 - onsets[note_index] - 14.0) / 25.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            SINGING_VIBRATO * (0.25 + delayed)
        };
        let vibrato = vibrato_depth
            * (2.0 * std::f32::consts::PI * 5.6 * frame as f32 / frames_per_second() + seed as f32)
                .sin();
        let midi = smoothed / weight.max(f32::EPSILON) + vibrato;
        let lf0 = ((midi - 57.0) * SEMITONE).clamp(minimum, maximum);
        contour.lf0_mut()[frame] = lf0;
        contour.timbre_lf0_mut()[frame] = lf0.clamp(-0.45, 0.75);
        contour.tract_mut()[frame] = voice.tract;
    }
}

fn validate_bpm(bpm: f32) -> Result<()> {
    if !bpm.is_finite() || !(20.0..=400.0).contains(&bpm) {
        return Err(Error::InvalidInput(
            "bpm must be finite and between 20 and 400".into(),
        ));
    }
    Ok(())
}

fn rap_input_and_onsets<S: AsRef<str>>(lines: &[S], bpm: f32) -> Result<(Input, Vec<f32>)> {
    if lines.is_empty() {
        return Err(Error::InvalidInput(
            "rap requires at least one lyric line".into(),
        ));
    }
    let step_frames = 60.0 / bpm * frames_per_second() / 4.0;
    let mut combined = Vec::new();
    let mut onsets = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        let tokens = parse_pinyin(line.as_ref());
        if tokens.len() < 2 {
            return Err(Error::InvalidInput(format!(
                "rap line {} contains no synthesizable syllables",
                line_index + 1
            )));
        }
        let ids: Vec<_> = tokens.iter().map(|token| token.id as usize).collect();
        let tones: Vec<_> = tokens.iter().map(|token| token.tone as usize).collect();
        let vowels: Vec<_> = (0..ids.len())
            .filter(|index| ids[*index] >= FINAL_START && !is_tail(&ids, &tones, *index))
            .collect();
        if vowels.is_empty() {
            return Err(Error::InvalidInput(format!(
                "rap line {} contains no vowels",
                line_index + 1
            )));
        }
        for syllable in 0..vowels.len() {
            let offset = if vowels.len() > 14 {
                syllable as f32 * 14.0 / vowels.len() as f32
            } else {
                (syllable * 14 / vowels.len()) as f32
            };
            onsets
                .push(LEAD_FRAMES + (line_index * 16) as f32 * step_frames + offset * step_frames);
        }

        if line_index == 0 {
            combined.push(tokens[0]);
        }
        combined.extend(tokens[1..tokens.len() - 1].iter().copied());
        if line_index + 1 < lines.len() {
            combined.push(Token {
                id: ID_PAU as u8,
                tone: 0,
                break_level: 3,
            });
        }
    }
    combined.push(Token {
        id: ID_EOS as u8,
        tone: 0,
        break_level: 4,
    });
    let ending = LEAD_FRAMES + (lines.len() * 16 - 1) as f32 * step_frames;
    onsets.push(ending);
    Ok((Input::from_tokens(combined)?, onsets))
}

fn on_beat_durations(input: &Input, natural: &[usize], onsets: &[f32]) -> Result<Vec<usize>> {
    let length = input.ids.len();
    let vowels: Vec<_> = (0..length)
        .filter(|index| {
            input.ids[*index] >= FINAL_START && !is_tail(&input.ids, &input.tones, *index)
        })
        .collect();
    if vowels.len() + 1 != onsets.len() {
        return Err(Error::InvalidInput(format!(
            "timing has {} note onsets for {} syllables",
            onsets.len().saturating_sub(1),
            vowels.len()
        )));
    }
    let mut durations = vec![0.0f32; length];
    let initials: Vec<_> = vowels
        .iter()
        .map(|index| {
            index
                .checked_sub(1)
                .filter(|previous| is_initial(input.ids[*previous]))
        })
        .collect();
    let leads: Vec<_> = initials
        .iter()
        .enumerate()
        .map(|(syllable, initial)| {
            if let Some(index) = initial {
                let available = if syllable == 0 {
                    13.0
                } else {
                    (onsets[syllable] - onsets[syllable - 1]) * 0.42
                };
                (natural[*index] as f32).min(13.0).min(available)
            } else {
                0.0
            }
        })
        .collect();
    let first = initials[0].unwrap_or(vowels[0]);
    if first > 0 {
        for value in &mut durations[..first] {
            *value = (onsets[0] - leads[0]) / first as f32;
        }
    }
    for syllable in 0..vowels.len() {
        let vowel = vowels[syllable];
        if let Some(initial) = initials[syllable] {
            durations[initial] = leads[syllable];
        }
        let mut room = onsets[syllable + 1] - onsets[syllable];
        if syllable + 1 < vowels.len() {
            room -= leads[syllable + 1];
        }
        let mut next = vowel + 1;
        if next < length && is_tail(&input.ids, &input.tones, next) {
            durations[next] = (room * 0.4).min(12.0);
            room -= durations[next];
            next += 1;
        }
        if next < length && input.ids[next] < INITIAL_START {
            let rest = (room * 0.3).min(14.0);
            room -= rest;
            durations[next] = if input.ids[next] == ID_PAU {
                rest
            } else {
                rest + 14.0
            };
        }
        durations[vowel] = room;
    }

    let mut output = Vec::with_capacity(length);
    let mut accumulator = 0.0f32;
    let mut previous = 0usize;
    for value in durations {
        accumulator += value.max(0.01);
        let end = ((accumulator + 0.5).floor() as usize).max(previous + 1);
        output.push(end - previous);
        previous = end;
    }
    if previous > MAX_FRAMES {
        return Err(Error::InvalidInput(
            "synthesized duration is too long for one request".into(),
        ));
    }
    Ok(output)
}

fn syllables(ids: &[usize], tones: &[usize], durations: &[usize]) -> Vec<Syllable> {
    let mut output: Vec<Syllable> = Vec::new();
    let mut frame = 0usize;
    for index in 0..ids.len() {
        let start = frame;
        frame += durations[index];
        let id = ids[index];
        if id < INITIAL_START {
            continue;
        }
        let continuation = index > 0 && is_initial(ids[index - 1]) || is_tail(ids, tones, index);
        if is_initial(id) || !continuation {
            output.push(Syllable {
                phoneme_start: index,
                phoneme_end: index + 1,
                start_frame: start,
                end_frame: frame,
            });
        } else if let Some(last) = output.last_mut() {
            last.phoneme_end = index + 1;
            last.end_frame = frame;
        }
    }
    output
}

fn is_initial(id: usize) -> bool {
    (INITIAL_START..=INITIAL_END).contains(&id)
}

fn is_tail(ids: &[usize], tones: &[usize], index: usize) -> bool {
    ids[index] == ERHUA_FINAL && tones[index] == 5 && index > 0 && ids[index - 1] >= FINAL_START
}

fn mixdown(harmonic: &[f32], noise: &[f32], cord: f32, air: f32) -> Vec<f32> {
    let length = harmonic.len().min(noise.len());
    let quiet = 0.6 + 0.4 * cord.min(1.0);
    let mut output = Vec::with_capacity(length);
    let mut levels = Vec::with_capacity(length.div_ceil(HOP));
    let mut maximum = 0.0f32;
    for index in 0..length {
        output.push(harmonic[index] * cord + noise[index] * air);
    }
    for chunk in output.chunks(HOP) {
        let level = chunk.iter().map(|value| value * value).sum::<f32>() / HOP as f32;
        levels.push(level);
        maximum = maximum.max(level);
    }
    let threshold = maximum * 0.01;
    let active: Vec<_> = levels
        .iter()
        .copied()
        .filter(|level| *level > threshold)
        .collect();
    let rms = (active.iter().sum::<f32>() / active.len().max(1) as f32).sqrt();
    let gain = if rms > 1e-5 { 0.17 * quiet / rms } else { 0.0 };
    for sample in &mut output {
        *sample = (*sample * gain).tanh();
    }
    output
}

fn add_samples(output: &mut [f32], input: &[f32], offset: usize, gain: f32) {
    if offset >= output.len() {
        return;
    }
    for (target, source) in output[offset..].iter_mut().zip(input) {
        *target += *source * gain;
    }
}

fn deterministic_hash(index: u32) -> f32 {
    let value = (index as f64 * 127.1 + 11.7).sin() * 43758.5453;
    (value - value.floor()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn local_model() -> Option<Model> {
        let path = std::env::var_os("LVDOU_MODEL").or_else(|| {
            let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/lvdou-89kb.lvd");
            default.exists().then(|| default.into_os_string())
        })?;
        Some(Model::from_file(path).expect("load local LVD2 model"))
    }

    #[test]
    fn official_presets_match_reference_values() {
        assert_eq!(VoicePreset::Child.style().pitch, 6.5);
        assert_eq!(VoicePreset::Uncle.style().tract, 0.84);
        assert_eq!(VoicePreset::Elf.style().speed, 1.2);
        assert_eq!(VoicePreset::Drama.style().range, 2.0);
        assert_eq!(VoicePreset::Cold.style().air, 1.6);
        assert_eq!(VoicePreset::Crowd.style().crowd, 12);
    }

    #[test]
    fn singing_aligns_the_last_syllable_with_the_final_onset() {
        let input = Input::from_tokens(parse_pinyin("ni3 hao3")).unwrap();
        let notes = [MusicalNote::new(60.0, 0.5), MusicalNote::new(62.0, 0.5)];
        let onsets = singing_onsets(&notes, 120.0).unwrap();
        let durations = on_beat_durations(&input, &vec![5; input.ids.len()], &onsets).unwrap();
        assert_eq!(durations.len(), input.ids.len());
        let mut frame = 0usize;
        let mut onset = 0usize;
        for (index, &duration) in durations.iter().enumerate() {
            if input.ids[index] >= FINAL_START {
                assert_eq!(frame, (onsets[onset] + 0.5).floor() as usize);
                onset += 1;
            }
            frame += duration;
        }
    }

    #[test]
    fn rap_timing_is_monotonic_and_has_an_end_marker() {
        let lines = ["ni3 hao3", "wo3 lai2 le5"];
        let (input, onsets) = rap_input_and_onsets(&lines, 96.0).unwrap();
        let vowel_count = input
            .ids
            .iter()
            .enumerate()
            .filter(|(index, id)| **id >= FINAL_START && !is_tail(&input.ids, &input.tones, *index))
            .count();
        assert_eq!(onsets.len(), vowel_count + 1);
        assert!(onsets.windows(2).all(|pair| pair[1] > pair[0]));
    }

    #[test]
    fn staged_pipeline_supports_tunable_render() {
        let Some(model) = local_model() else {
            return;
        };
        let input = Input::from_tokens(parse_pinyin("ni3 hao3")).unwrap();
        let mut plan = model.plan_synthesis(&input, 1.0).unwrap();
        let original = plan.frames();
        let mut durations = plan.durations().to_vec();
        durations[1] += 4;
        plan.set_durations(&durations).unwrap();
        assert_eq!(plan.frames(), original + 4);

        let mut contour = plan.pitch(&model).unwrap();
        let voice = VoicePreset::Child.style();
        tune_voice(&mut contour, &voice);
        let audio = plan
            .render(&model, &contour, 7)
            .unwrap()
            .mix(voice.cord, voice.air)
            .unwrap();
        assert_eq!(audio.samples.len(), plan.frames() * HOP);
        assert!(audio.samples.iter().all(|sample| sample.is_finite()));
        assert!(audio.samples.iter().any(|sample| sample.abs() > 0.01));
    }

    #[test]
    fn singing_and_rap_render_finite_audio() {
        let Some(model) = local_model() else {
            return;
        };
        let singing = model
            .synthesize_singing(
                "ni3 hao3",
                &[MusicalNote::new(60.0, 1.0), MusicalNote::new(64.0, 1.0)],
                104.0,
                &VoicePreset::Lvdou.style(),
                11,
            )
            .unwrap();
        assert!(!singing.samples.is_empty());
        assert!(singing.samples.iter().all(|sample| sample.is_finite()));
        assert!(singing.samples.iter().any(|sample| sample.abs() > 0.01));

        let rap = model
            .synthesize_rap(
                &["ni3 hao3", "wo3 lai2 le5"],
                96.0,
                &VoicePreset::Lvdou.style(),
                12,
            )
            .unwrap();
        assert!(!rap.samples.is_empty());
        assert!(rap.samples.iter().all(|sample| sample.is_finite()));
        assert!(rap.samples.iter().any(|sample| sample.abs() > 0.01));
    }
}
