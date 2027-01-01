//! Pure Rust inference core for Lvdou TTS.

#![forbid(unsafe_code)]

mod bitstream;
mod constants;
mod fft;
mod frontend;
pub mod g2p;
mod g2p_pinyin_table;
mod model;
mod network;
pub mod performance;
mod rng;
mod vocode;

pub use constants::{HOP, SAMPLE_RATE};
pub use frontend::{parse_pinyin, Input, Token, VOCAB};
pub use g2p::{G2pError, G2pModel};
pub use model::{Audio, Model, DEFAULT_SEED};
pub use performance::{
    MusicalNote, PitchContour, RenderedSpeech, Syllable, SynthesisPlan, VoicePreset, VoiceStyle,
};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Io(String),
    ModelFormat(String),
    InvalidInput(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(formatter, "I/O error: {message}"),
            Self::ModelFormat(message) => write!(formatter, "invalid model: {message}"),
            Self::InvalidInput(message) => write!(formatter, "invalid input: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}
