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

    #[cfg(feature = "playback")]
    pub fn ensure_supported(&self) -> Result<()> {
        Ok(())
    }

    #[cfg(not(feature = "playback"))]
    pub fn ensure_supported(&self) -> Result<()> {
        if matches!(self, Self::Play) {
            anyhow::bail!(
                "此构建未启用音频播放；请使用 --output 保存文件，或使用 --stdout 输出到标准输出"
            );
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_mode_prefers_stdout_then_file_then_play() {
        assert_eq!(OutputMode::from_flags(None, false), OutputMode::Play);
        assert_eq!(OutputMode::from_flags(None, true), OutputMode::Stdout);
        assert_eq!(
            OutputMode::from_flags(Some(PathBuf::from("a.wav")), false),
            OutputMode::File(PathBuf::from("a.wav"))
        );
        assert_eq!(
            OutputMode::from_flags(Some(PathBuf::from("a.wav")), true),
            OutputMode::Stdout
        );
    }
}
