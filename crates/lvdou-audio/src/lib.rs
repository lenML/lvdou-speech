//! Audio encoding and text segmentation helpers shared by the CLI and server.

#[cfg(feature = "mp3")]
use anyhow::Context;
use anyhow::{anyhow, Result};
use lvdou_core::{Audio, SAMPLE_RATE};

/// Supported response formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Wav,
    Pcm,
    #[cfg(feature = "mp3")]
    Mp3,
    #[cfg(feature = "flac")]
    Flac,
    #[cfg(feature = "opus")]
    Opus,
    #[cfg(feature = "aac")]
    Aac,
}

/// Names of the formats enabled in this build.
pub const SUPPORTED_FORMATS: &[&str] = &[
    "wav",
    "pcm",
    #[cfg(feature = "mp3")]
    "mp3",
    #[cfg(feature = "flac")]
    "flac",
    #[cfg(feature = "opus")]
    "opus",
    #[cfg(feature = "aac")]
    "aac",
];

impl AudioFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "wav" => Some(Self::Wav),
            "pcm" => Some(Self::Pcm),
            #[cfg(feature = "mp3")]
            "mp3" => Some(Self::Mp3),
            #[cfg(feature = "flac")]
            "flac" => Some(Self::Flac),
            #[cfg(feature = "opus")]
            "opus" => Some(Self::Opus),
            #[cfg(feature = "aac")]
            "aac" => Some(Self::Aac),
            _ => None,
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Wav => "audio/wav",
            Self::Pcm => "audio/pcm",
            #[cfg(feature = "mp3")]
            Self::Mp3 => "audio/mpeg",
            #[cfg(feature = "flac")]
            Self::Flac => "audio/flac",
            #[cfg(feature = "opus")]
            Self::Opus => "audio/ogg",
            #[cfg(feature = "aac")]
            Self::Aac => "audio/aac",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Pcm => "pcm",
            #[cfg(feature = "mp3")]
            Self::Mp3 => "mp3",
            #[cfg(feature = "flac")]
            Self::Flac => "flac",
            #[cfg(feature = "opus")]
            Self::Opus => "opus",
            #[cfg(feature = "aac")]
            Self::Aac => "aac",
        }
    }
}

impl std::fmt::Display for AudioFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Wav => "wav",
            Self::Pcm => "pcm",
            #[cfg(feature = "mp3")]
            Self::Mp3 => "mp3",
            #[cfg(feature = "flac")]
            Self::Flac => "flac",
            #[cfg(feature = "opus")]
            Self::Opus => "opus",
            #[cfg(feature = "aac")]
            Self::Aac => "aac",
        })
    }
}

/// Encode mono 24 kHz float samples in the requested format.
pub fn encode(samples: &[f32], format: AudioFormat) -> Result<Vec<u8>> {
    match format {
        AudioFormat::Wav => Ok(wav_bytes(samples)),
        AudioFormat::Pcm => Ok(pcm_s16le_bytes(samples)),
        #[cfg(feature = "mp3")]
        AudioFormat::Mp3 => encode_mp3(samples),
        #[cfg(feature = "flac")]
        AudioFormat::Flac => encode_flac(samples),
        #[cfg(feature = "opus")]
        AudioFormat::Opus => encode_opus(samples),
        #[cfg(feature = "aac")]
        AudioFormat::Aac => encode_aac(samples),
    }
}

/// Encode an [`Audio`] value.
pub fn encode_audio(audio: &Audio, format: AudioFormat) -> Result<Vec<u8>> {
    if audio.sample_rate != SAMPLE_RATE {
        return Err(anyhow!(
            "unsupported sample rate {} (expected {SAMPLE_RATE})",
            audio.sample_rate
        ));
    }
    encode(&audio.samples, format)
}

/// Raw signed 16-bit little-endian mono PCM at 24 kHz.
pub fn pcm_s16le_bytes(samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// A complete RIFF/WAVE file with 16-bit mono PCM.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let pcm = pcm_s16le_bytes(samples);
    let data_size = pcm.len() as u32;
    let channels: u16 = 1;
    let bits_per_sample: u16 = 16;
    let byte_rate = SAMPLE_RATE * channels as u32 * bits_per_sample as u32 / 8;
    let block_align = channels * bits_per_sample / 8;
    let mut bytes = Vec::with_capacity(44 + pcm.len());
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36u32.saturating_add(data_size)).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    bytes.extend_from_slice(&pcm);
    bytes
}

#[cfg(feature = "mp3")]
fn encode_mp3(samples: &[f32]) -> Result<Vec<u8>> {
    use chelys::mp3::{ChannelMode, Config, Encoder, Rate};

    let config =
        Config::new(SAMPLE_RATE, ChannelMode::Mono, Rate::Constant { kbps: 64 }).info_tag(true);
    let mut encoder = Encoder::new(config).context("create MP3 encoder")?;
    let tag_len = encoder.info_tag_len();
    let mut out = Vec::new();
    encoder
        .encode_interleaved(samples, &mut out)
        .map_err(|error| anyhow!("MP3 input error: {error}"))?;
    let finished = encoder.finish(&mut out);
    if let (Some(tag), Some(tag_len)) = (finished.info_tag, tag_len) {
        if out.len() >= tag_len {
            out[..tag_len].copy_from_slice(&tag);
        }
    }
    Ok(out)
}

#[cfg(feature = "flac")]
fn encode_flac(samples: &[f32]) -> Result<Vec<u8>> {
    use flacenc::bitsink::ByteSink;
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let pcm: Vec<i32> = samples
        .iter()
        .map(|&sample| (sample.clamp(-1.0, 1.0) * 32767.0).round() as i32)
        .collect();
    let source = flacenc::source::MemSource::from_samples(&pcm, 1, 16, SAMPLE_RATE as usize);
    let config = flacenc::config::Encoder::default();
    let block_size = config.block_size;
    let config = config
        .into_verified()
        .map_err(|(_, error)| anyhow!("FLAC config error: {error:?}"))?;
    let stream = flacenc::encode_with_fixed_block_size(&config, source, block_size)
        .map_err(|error| anyhow!("FLAC encode error: {error:?}"))?;
    let mut sink = ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|error| anyhow!("FLAC write error: {error:?}"))?;
    Ok(sink.into_inner())
}

#[cfg(feature = "opus")]
fn encode_opus(samples: &[f32]) -> Result<Vec<u8>> {
    use opus_pure::{Application, OpusEncoder};

    let mut encoder = OpusEncoder::new(SAMPLE_RATE as i32, 1, Application::Audio)
        .map_err(|error| anyhow!("Opus init error: {error}"))?;
    encoder.bitrate_bps = 32_000;
    encoder
        .encode_ogg(samples, Vec::new())
        .map_err(|error| anyhow!("Opus encode error: {error}"))
}

#[cfg(feature = "aac")]
fn encode_aac(samples: &[f32]) -> Result<Vec<u8>> {
    use chelys::aac::{Config, Encoder, Rate};

    let mut out = Vec::new();
    for bitrate in [64_000, 48_000, 32_000, 24_000, 16_000, 8_000] {
        let config = Config::new(
            SAMPLE_RATE,
            1,
            Rate::Constant {
                bits_per_second: bitrate,
            },
        );
        let Ok(mut encoder) = Encoder::new(config) else {
            continue;
        };
        encoder
            .encode_interleaved(samples, &mut out)
            .map_err(|error| anyhow!("AAC input error: {error}"))?;
        encoder.finish(&mut out);
        return Ok(out);
    }
    Err(anyhow!(
        "no supported AAC bitrate for {SAMPLE_RATE} Hz mono"
    ))
}

/// Split Chinese/English text at sentence boundaries while preserving the punctuation.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        current.push(character);
        if matches!(character, '。' | '！' | '？' | '!' | '?' | '\n') {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
            current.clear();
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    out
}

/// Insert a short silence between independently synthesized sentences.
pub fn join_with_gap(parts: &[Audio], gap_seconds: f32) -> Audio {
    let gap = (SAMPLE_RATE as f32 * gap_seconds).round().max(0.0) as usize;
    let mut samples = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 && gap > 0 {
            samples.extend(std::iter::repeat_n(0.0f32, gap));
        }
        samples.extend_from_slice(&part.samples);
    }
    Audio {
        sample_rate: SAMPLE_RATE,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_length_are_consistent() {
        let wav = wav_bytes(&[0.0, 0.5, -0.5]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 6);
    }

    #[test]
    fn sentence_split_keeps_punctuation() {
        assert_eq!(
            split_sentences("你好。今天怎么样？好！"),
            vec!["你好。", "今天怎么样？", "好！"]
        );
        assert_eq!(split_sentences("   "), Vec::<String>::new());
    }

    #[test]
    fn silence_gap_is_inserted_between_parts() {
        let audio = Audio {
            sample_rate: SAMPLE_RATE,
            samples: vec![0.0; 10],
        };
        let joined = join_with_gap(&[audio.clone(), audio], 0.001);
        assert_eq!(joined.samples.len(), 20 + 24);
    }

    #[test]
    fn base_formats_have_expected_magic() {
        let samples = vec![0.0f32; 2_000];
        assert_eq!(&encode(&samples, AudioFormat::Wav).unwrap()[..4], b"RIFF");
        assert_eq!(encode(&samples, AudioFormat::Pcm).unwrap().len(), 4_000);
    }

    #[cfg(feature = "mp3")]
    #[test]
    fn mp3_has_expected_magic() {
        let mp3 = encode(&vec![0.0f32; 2_000], AudioFormat::Mp3).unwrap();
        assert!(mp3.len() > 100);
        assert!(mp3.starts_with(b"ID3") || mp3[0] == 0xFF);
    }

    #[cfg(feature = "flac")]
    #[test]
    fn flac_has_expected_magic() {
        assert_eq!(
            &encode(&vec![0.0f32; 2_000], AudioFormat::Flac).unwrap()[..4],
            b"fLaC"
        );
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_has_expected_magic() {
        assert_eq!(
            &encode(&vec![0.0f32; 2_000], AudioFormat::Opus).unwrap()[..4],
            b"OggS"
        );
    }

    #[cfg(feature = "aac")]
    #[test]
    fn aac_has_expected_magic() {
        let aac = encode(&vec![0.0f32; 2_000], AudioFormat::Aac).unwrap();
        assert!(aac.len() > 100);
        assert_eq!(aac[0], 0xFF);
        assert_eq!(aac[1] & 0xF0, 0xF0);
    }

    #[test]
    fn parse_only_accepts_enabled_formats() {
        for name in SUPPORTED_FORMATS {
            assert!(AudioFormat::parse(name).is_some(), "{name} should parse");
        }
        for name in ["mp3", "flac", "opus", "aac"] {
            if !SUPPORTED_FORMATS.contains(&name) {
                assert!(
                    AudioFormat::parse(name).is_none(),
                    "{name} should be disabled"
                );
            }
        }
    }
}
