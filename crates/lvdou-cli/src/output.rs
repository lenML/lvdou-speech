use anyhow::{Context, Result};
use lvdou_audio::{encode_audio, AudioFormat};
use lvdou_core::Audio;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::playback;

#[derive(Debug, PartialEq, Eq)]
pub enum OutputMode {
    Play,
    File(PathBuf),
    Stdout,
}

impl OutputMode {
    pub fn from_flags(output: Option<PathBuf>, stdout: bool) -> Self {
        if stdout {
            Self::Stdout
        } else if let Some(path) = output {
            Self::File(path)
        } else {
            Self::Play
        }
    }
}

pub fn write_audio(audio: Audio, format: &str, mode: OutputMode) -> Result<()> {
    match mode {
        OutputMode::Play => playback::play(&audio),
        OutputMode::File(path) => {
            let bytes = encode(audio, format)?;
            fs::write(&path, &bytes).with_context(|| format!("写入 {} 失败", path.display()))
        }
        OutputMode::Stdout => {
            let bytes = encode(audio, format)?;
            std::io::stdout().write_all(&bytes)?;
            Ok(())
        }
    }
}

fn encode(audio: Audio, format: &str) -> Result<Vec<u8>> {
    let format =
        AudioFormat::parse(format).with_context(|| format!("不支持的输出格式：{format}"))?;
    encode_audio(&audio, format)
}
