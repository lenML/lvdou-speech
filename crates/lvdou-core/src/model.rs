//! LVD2 model loading, synthesis orchestration, and audio containers.

use std::path::Path;

use crate::bitstream::Decoder;
use crate::frontend::{parse_pinyin, Input, N_BREAKS, N_TONES, VOCAB};
use crate::network;
use crate::vocode;
use crate::{Error, Result, HOP, SAMPLE_RATE};

pub const DEFAULT_SEED: u32 = 0x9E37_79B9;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Config {
    pub d: usize,
    pub h: usize,
    pub enc: usize,
    pub pit: usize,
    pub dec: usize,
    pub dp: usize,
    pub kh: usize,
    pub kn: usize,
    pub kp: usize,
    pub k_enc: usize,
    pub k_dec: usize,
    pub bits: u8,
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub depthwise: Vec<f32>,
    pub w1: Vec<f32>,
    pub w2: Vec<f32>,
    pub gain: Vec<f32>,
    pub bias: Vec<f32>,
    pub w1_bias: Vec<f32>,
}

pub struct Model {
    pub(crate) config: Config,
    pub(crate) e_ph: Vec<f32>,
    pub(crate) e_tone: Vec<f32>,
    pub(crate) e_brk: Vec<f32>,
    pub(crate) e_prev: Vec<f32>,
    pub(crate) dur_w: Vec<f32>,
    pub(crate) dur_b: Vec<f32>,
    pub(crate) p_in: Vec<f32>,
    pub(crate) p_pos: Vec<f32>,
    pub(crate) p_out: Vec<f32>,
    pub(crate) p_b: Vec<f32>,
    pub(crate) d_pos: Vec<f32>,
    pub(crate) out: Vec<f32>,
    pub(crate) out_b: Vec<f32>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) phase: Vec<f32>,
    pub(crate) nmod: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Audio {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl Audio {
    pub fn to_pcm_s16le_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.samples.len() * 2);
        for &sample in &self.samples {
            let value = (sample.clamp(-1.0, 1.0) * 32767.0).round_ties_even() as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn to_wav_bytes(&self) -> Vec<u8> {
        let pcm = self.to_pcm_s16le_bytes();
        let data_size = pcm.len() as u32;
        let channels: u16 = 1;
        let bits_per_sample: u16 = 16;
        let byte_rate = self.sample_rate * channels as u32 * bits_per_sample as u32 / 8;
        let block_align = channels * bits_per_sample / 8;
        let mut bytes = Vec::with_capacity(44 + pcm.len());
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36u32.saturating_add(data_size)).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&self.sample_rate.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits_per_sample.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.extend_from_slice(&pcm);
        bytes
    }
}

impl Model {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let bytes = std::fs::read(path.as_ref()).map_err(|error| {
            Error::Io(format!(
                "failed to read model {}: {error}",
                path.as_ref().display()
            ))
        })?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 24 {
            return Err(Error::ModelFormat(
                "model is shorter than the LVD2 header".into(),
            ));
        }
        if &bytes[0..4] != b"LVD2" {
            return Err(Error::ModelFormat(
                "invalid model magic; expected LVD2".into(),
            ));
        }
        let config = Config {
            d: bytes[4] as usize,
            h: bytes[5] as usize,
            enc: bytes[6] as usize,
            pit: bytes[7] as usize,
            dec: bytes[8] as usize,
            dp: bytes[9] as usize,
            kh: bytes[10] as usize,
            kn: bytes[11] as usize,
            kp: bytes[12] as usize,
            k_enc: bytes[13] as usize,
            k_dec: bytes[14] as usize,
            bits: bytes[15],
        };
        validate_config(&config)?;

        let base_bits = config.bits;
        let precision = |minimum: u8| base_bits.max(minimum);
        let block_count = config.enc + config.pit + config.dec;
        let bands = config.kh + config.kn + config.kp;
        let mut decoder = Decoder::new(&bytes[16..]);

        let e_ph = decoder.tensor(VOCAB, config.d, precision(5))?;
        let e_tone = decoder.tensor(N_TONES, config.d, precision(6))?;
        let e_brk = decoder.tensor(N_BREAKS, config.d, precision(6))?;
        let e_prev = decoder.tensor(N_BREAKS, config.d, precision(6))?;
        let dur_w = decoder.tensor(1, config.d, precision(8))?;
        let dur_b = decoder.tensor(1, 1, 8)?;
        let p_in = decoder.tensor(config.dp, config.d, base_bits)?;
        let p_pos = decoder.tensor(config.dp, 4, precision(6))?;
        let p_out = decoder.tensor(1, config.dp, precision(8))?;
        let p_b = decoder.tensor(1, 1, 8)?;
        let d_pos = decoder.tensor(config.d, 5, precision(6))?;
        let out = decoder.tensor(bands, config.d, precision(6))?;
        let out_b = decoder.tensor(1, bands, 8)?;

        let mut blocks = Vec::with_capacity(block_count);
        for layer in 0..block_count {
            let pitch_layer = layer >= config.enc && layer < config.enc + config.pit;
            let channels = if pitch_layer { config.dp } else { config.d };
            let hidden = if pitch_layer { config.dp * 2 } else { config.h };
            let kernel = if layer < config.enc {
                config.k_enc
            } else {
                config.k_dec
            };
            let depthwise = decoder.tensor(channels, kernel, precision(5))?;
            let w1 = decoder.tensor(hidden, channels, base_bits)?;
            let w2 = decoder.tensor(channels, hidden, base_bits)?;
            let gain = decoder.tensor(1, channels, 8)?;
            let bias = decoder.tensor(1, channels, 8)?;
            let w1_bias = decoder.tensor(1, hidden, 8)?;
            blocks.push(Block {
                depthwise,
                w1,
                w2,
                gain,
                bias,
                w1_bias,
            });
        }
        let phase = decoder.tensor(1, 16, 8)?;
        let nmod = decoder.tensor(1, 2, 8)?;

        Ok(Self {
            config,
            e_ph,
            e_tone,
            e_brk,
            e_prev,
            dur_w,
            dur_b,
            p_in,
            p_pos,
            p_out,
            p_b,
            d_pos,
            out,
            out_b,
            blocks,
            phase,
            nmod,
        })
    }

    pub fn synthesize_pinyin(&self, pinyin: &str, speed: f32, seed: u32) -> Result<Audio> {
        let tokens = parse_pinyin(pinyin);
        let input = Input::from_tokens(tokens)?;
        self.synthesize_input(&input, speed, seed)
    }

    pub fn synthesize_input(&self, input: &Input, speed: f32, seed: u32) -> Result<Audio> {
        let planned = network::plan(self, input, speed)?;
        let pitched = network::pitch(self, &planned)?;
        let envelope = network::render(self, &planned, &pitched)?;
        let rendered = vocode::vocode(self, &pitched.lf0, &envelope, planned.frames, seed, None);
        let mut samples = Vec::with_capacity(rendered.harmonic.len());
        for (harmonic, noise) in rendered.harmonic.iter().zip(&rendered.noise) {
            samples.push(harmonic + noise);
        }
        debug_assert_eq!(samples.len(), planned.frames * HOP);
        Ok(Audio {
            sample_rate: SAMPLE_RATE,
            samples,
        })
    }
}

fn validate_config(config: &Config) -> Result<()> {
    let block_count = config.enc + config.pit + config.dec;
    let bands = config.kh + config.kn + config.kp;
    if config.d == 0
        || config.d > 2048
        || config.h == 0
        || config.h > 4096
        || config.dp == 0
        || config.dp > 2048
        || config.kh < 2
        || config.kh > 512
        || config.kn < 2
        || config.kn > 512
        || config.kp > 64
        || config.k_enc == 0
        || config.k_enc > 31
        || config.k_dec == 0
        || config.k_dec > 31
        || block_count == 0
        || block_count > 32
        || bands == 0
        || !(2..=16).contains(&config.bits)
    {
        return Err(Error::ModelFormat(
            "unsupported or invalid LVD2 configuration".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_model() -> Option<Model> {
        let path = std::env::var_os("LVDOU_MODEL").or_else(|| {
            let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/lvdou-89kb.lvd");
            default.exists().then(|| default.into_os_string())
        })?;
        Some(Model::from_file(path).expect("load local LVD2 model"))
    }

    #[test]
    fn rejects_bad_headers() {
        assert!(matches!(
            Model::from_bytes(b"LVD2"),
            Err(Error::ModelFormat(_))
        ));
        assert!(matches!(
            Model::from_bytes(b"NOPE01234567890123456789"),
            Err(Error::ModelFormat(_))
        ));
    }

    #[test]
    fn validates_speed_and_input() {
        let Some(model) = local_model() else {
            return;
        };
        assert!(matches!(
            model.synthesize_pinyin("ni3 hao3", 0.1, DEFAULT_SEED),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            model.synthesize_pinyin("", 1.0, DEFAULT_SEED),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn synthesizes_reference_shape() {
        let Some(model) = local_model() else {
            return;
        };
        let audio = model
            .synthesize_pinyin("ni3 hao3", 1.0, DEFAULT_SEED)
            .unwrap();
        assert_eq!(audio.sample_rate, SAMPLE_RATE);
        assert_eq!(audio.samples.len() % HOP, 0);
        assert!(audio.samples.len() > HOP * 10);
        assert!(audio.samples.iter().all(|sample| sample.is_finite()));
        let peak = audio
            .samples
            .iter()
            .fold(0.0f32, |max, sample| max.max(sample.abs()));
        assert!((0.05..0.95).contains(&peak), "unexpected peak {peak}");
        let wav = audio.to_wav_bytes();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + audio.samples.len() * 2);
        assert_eq!(audio.to_pcm_s16le_bytes().len(), audio.samples.len() * 2);
    }
}
