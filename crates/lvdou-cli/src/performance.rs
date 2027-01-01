use anyhow::{bail, Context, Result};
use clap::{Args, ValueEnum};
use lvdou_core::{Audio, Model, MusicalNote, VoicePreset, VoiceStyle, DEFAULT_SEED};

const SINGING_BPM: f32 = 104.0;
const RAP_BPM: f32 = 96.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum VoicePresetArg {
    Lvdou,
    Robot,
    Child,
    Uncle,
    Elf,
    Drama,
    Cold,
    Crowd,
}

impl VoicePresetArg {
    fn core(self) -> VoicePreset {
        match self {
            Self::Lvdou => VoicePreset::Lvdou,
            Self::Robot => VoicePreset::Robot,
            Self::Child => VoicePreset::Child,
            Self::Uncle => VoicePreset::Uncle,
            Self::Elf => VoicePreset::Elf,
            Self::Drama => VoicePreset::Drama,
            Self::Cold => VoicePreset::Cold,
            Self::Crowd => VoicePreset::Crowd,
        }
    }
}

#[derive(Debug, Clone, Args)]
pub struct PerformanceArgs {
    /// 声音预设：lvdou、robot、child、uncle、elf、drama、cold、crowd
    #[arg(long, value_enum, default_value_t = VoicePresetArg::Lvdou)]
    voice: VoicePresetArg,
    /// 音高偏移，单位为半音
    #[arg(long, allow_hyphen_values = true, value_name = "SEMITONES")]
    pitch: Option<f32>,
    /// 语调起伏倍数，0 为平调
    #[arg(long, value_name = "FACTOR")]
    range: Option<f32>,
    /// 声道长度倍数，越大越稚嫩，越小越低沉
    #[arg(long, value_name = "FACTOR")]
    tract: Option<f32>,
    /// 声带谐波增益
    #[arg(long, value_name = "GAIN")]
    cord: Option<f32>,
    /// 气流噪声增益
    #[arg(long, value_name = "GAIN")]
    air: Option<f32>,
    /// 颤抖幅度，单位为半音
    #[arg(long, value_name = "SEMITONES")]
    shake: Option<f32>,
    /// 合唱人数，1 为单人
    #[arg(long, value_name = "COUNT")]
    crowd: Option<u32>,
    /// 唱歌乐谱；每个音节对应一个音，如 "C4:1 E4:1 G4:2"
    #[arg(long, value_name = "SCORE", conflicts_with = "rap")]
    sing: Option<String>,
    /// 按小节和 BPM 对齐说唱；输入中的换行表示新的一行
    #[arg(long, conflicts_with = "sing")]
    rap: bool,
    /// 节拍速度，单位为每分钟拍数；唱歌默认 104，说唱默认 96
    #[arg(long, value_name = "BPM")]
    bpm: Option<f32>,
    /// 说话语速，范围 0.25 到 4.0；唱歌和说唱请用 --bpm
    #[arg(long, value_name = "SPEED")]
    speed: Option<f32>,
}

impl PerformanceArgs {
    pub fn validate(&self) -> Result<()> {
        if let Some(speed) = self.speed {
            if !speed.is_finite() || !(0.25..=4.0).contains(&speed) {
                bail!("--speed 必须在 0.25 到 4.0 之间");
            }
        }
        if self.speed.is_some() && (self.sing.is_some() || self.rap) {
            bail!("--speed 不能和 --sing 或 --rap 同时使用；请用 --bpm 控制节拍");
        }
        if self.bpm.is_some() && self.sing.is_none() && !self.rap {
            bail!("--bpm 需要和 --sing 或 --rap 同时使用");
        }
        Ok(())
    }

    fn style(&self) -> VoiceStyle {
        let mut style = self.voice.core().style();
        if let Some(speed) = self.speed {
            style.speed = speed;
        }
        if let Some(value) = self.pitch {
            style.pitch = value;
        }
        if let Some(value) = self.range {
            style.range = value;
        }
        if let Some(value) = self.tract {
            style.tract = value;
        }
        if let Some(value) = self.cord {
            style.cord = value;
        }
        if let Some(value) = self.air {
            style.air = value;
        }
        if let Some(value) = self.shake {
            style.shake = value;
        }
        if let Some(value) = self.crowd {
            style.crowd = value;
        }
        style
    }

    fn uses_plain_voice(&self, style: &VoiceStyle) -> bool {
        self.voice == VoicePresetArg::Lvdou
            && style.pitch == VoiceStyle::default().pitch
            && style.range == VoiceStyle::default().range
            && style.tract == VoiceStyle::default().tract
            && style.cord == VoiceStyle::default().cord
            && style.air == VoiceStyle::default().air
            && style.shake == VoiceStyle::default().shake
            && style.crowd == VoiceStyle::default().crowd
    }

    pub fn synthesize<F>(&self, model: &Model, text: &str, convert: F) -> Result<Audio>
    where
        F: Fn(&str) -> Result<String>,
    {
        self.validate()?;
        let style = self.style();
        if let Some(score) = &self.sing {
            let notes = parse_score(score)?;
            let reading = convert(text)?;
            return model
                .synthesize_singing(
                    &reading,
                    &notes,
                    self.bpm.unwrap_or(SINGING_BPM),
                    &style,
                    DEFAULT_SEED,
                )
                .context("唱歌合成失败");
        }
        if self.rap {
            let lines = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(&convert)
                .collect::<Result<Vec<_>>>()?;
            return model
                .synthesize_rap(&lines, self.bpm.unwrap_or(RAP_BPM), &style, DEFAULT_SEED)
                .context("说唱合成失败");
        }

        let reading = convert(text)?;
        if self.uses_plain_voice(&style) {
            return model
                .synthesize_pinyin(&reading, style.speed, DEFAULT_SEED)
                .context("合成失败");
        }
        model
            .synthesize_voice(&reading, &style, DEFAULT_SEED)
            .context("合成失败")
    }
}

fn parse_score(score: &str) -> Result<Vec<MusicalNote>> {
    let notes = score
        .split_whitespace()
        .map(parse_score_note)
        .collect::<Result<Vec<_>>>()?;
    if notes.is_empty() {
        bail!("--sing 乐谱不能为空");
    }
    Ok(notes)
}

fn parse_score_note(token: &str) -> Result<MusicalNote> {
    let (pitch, beats) = match token.rsplit_once(':') {
        Some((pitch, beats)) => {
            let beats = beats
                .parse::<f32>()
                .with_context(|| format!("无效的音符时长：{token}"))?;
            (pitch, beats)
        }
        None => (token, 1.0),
    };
    if !beats.is_finite() || beats <= 0.0 {
        bail!("音符时长必须是正数：{token}");
    }
    Ok(MusicalNote::new(parse_pitch(pitch, token)?, beats))
}

fn parse_pitch(pitch: &str, token: &str) -> Result<f32> {
    if let Ok(midi) = pitch.parse::<i32>() {
        if !(0..=127).contains(&midi) {
            bail!("MIDI 音高必须在 0 到 127 之间：{token}");
        }
        return Ok(midi as f32);
    }

    let mut chars = pitch.chars();
    let letter = chars
        .next()
        .with_context(|| format!("无效的音符：{token}"))?
        .to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => bail!("无效的音符：{token}"),
    };
    let rest: String = chars.collect();
    let (accidental, octave) = if let Some(rest) = rest.strip_prefix('#') {
        (1, rest)
    } else if let Some(rest) = rest.strip_prefix('b') {
        (-1, rest)
    } else {
        (0, rest.as_str())
    };
    let octave = octave
        .parse::<i32>()
        .with_context(|| format!("音符缺少八度：{token}"))?;
    let midi = (octave + 1) * 12 + base + accidental;
    if !(0..=127).contains(&midi) {
        bail!("音高超出 MIDI 范围：{token}");
    }
    Ok(midi as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_note_names_accidentals_durations_and_midi() {
        let notes = parse_score("C4:1 F#4:0.5 Bb3:2 69").unwrap();
        assert_eq!(
            notes,
            [
                MusicalNote::new(60.0, 1.0),
                MusicalNote::new(66.0, 0.5),
                MusicalNote::new(58.0, 2.0),
                MusicalNote::new(69.0, 1.0),
            ]
        );
    }

    #[test]
    fn rejects_empty_or_malformed_scores() {
        assert!(parse_score("  ").is_err());
        assert!(parse_score("C4:0").is_err());
        assert!(parse_score("H4").is_err());
        assert!(parse_score("128").is_err());
    }
}
