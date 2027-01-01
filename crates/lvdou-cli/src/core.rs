mod output;
mod playback;

use anyhow::{Context, Result};
use clap::Parser;
use lvdou_core::{G2pModel, Model, DEFAULT_SEED};

#[derive(Parser, Debug)]
#[command(
    name = "lvdou-speech-core",
    version,
    about = "绿豆 TTS 命令行合成器（外部模型版）"
)]
struct Cli {
    /// 语音模型 .lvd 文件
    #[arg(long, value_name = "FILE")]
    model: std::path::PathBuf,
    /// 汉字转拼音模型 .zg2u 文件（--pinyin 时可省略）
    #[arg(long, value_name = "FILE")]
    g2p: Option<std::path::PathBuf>,
    /// 直接输入带声调拼音，例如 "ni3 hao3"
    #[arg(long)]
    pinyin: bool,
    /// 语速，范围 0.25 到 4.0
    #[arg(long, default_value_t = 1.0)]
    speed: f32,
    /// 保存或输出到管道时的编码格式（见 --help 中当前构建支持的格式）
    #[arg(long, default_value = "wav")]
    format: String,
    /// 保存到文件；省略且未指定 --stdout 时直接播放
    #[arg(short, long, value_name = "FILE")]
    output: Option<std::path::PathBuf>,
    /// 将编码后的音频写到标准输出，便于管道使用；不播放
    #[arg(long, conflicts_with = "output")]
    stdout: bool,
    /// 要合成的文本
    #[arg(value_name = "TEXT")]
    text: String,
}

impl Cli {
    fn output_mode(&self) -> output::OutputMode {
        output::OutputMode::from_flags(self.output.clone(), self.stdout)
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    cli.output_mode().ensure_supported()?;
    if !(0.25..=4.0).contains(&cli.speed) || !cli.speed.is_finite() {
        anyhow::bail!("--speed 必须在 0.25 到 4.0 之间");
    }
    let reading = if cli.pinyin {
        cli.text.clone()
    } else {
        let g2p_path = cli
            .g2p
            .as_ref()
            .context("合成汉字需要 --g2p <zg2u>，或使用 --pinyin")?;
        let g2p = G2pModel::from_file(g2p_path)
            .map_err(|error| anyhow::anyhow!("无法加载 G2P 模型：{error}"))?;
        g2p.convert(&cli.text)
            .map_err(|error| anyhow::anyhow!("文本转拼音失败：{error}"))?
    };
    let model = Model::from_file(&cli.model)
        .map_err(|error| anyhow::anyhow!("无法加载语音模型：{error}"))?;
    let audio = model
        .synthesize_pinyin(&reading, cli.speed, DEFAULT_SEED)
        .map_err(|error| anyhow::anyhow!("合成失败：{error}"))?;
    output::write_audio(audio, &cli.format, cli.output_mode())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::OutputMode;

    #[test]
    fn defaults_to_playback() {
        let cli = Cli::try_parse_from([
            "lvdou-speech-core",
            "--model",
            "model.lvd",
            "--pinyin",
            "ni3 hao3",
        ])
        .unwrap();
        assert_eq!(cli.output_mode(), OutputMode::Play);
    }

    #[test]
    fn output_saves_to_file() {
        let cli = Cli::try_parse_from([
            "lvdou-speech-core",
            "--model",
            "model.lvd",
            "--pinyin",
            "--output",
            "hello.wav",
            "ni3 hao3",
        ])
        .unwrap();
        assert_eq!(
            cli.output_mode(),
            OutputMode::File(std::path::PathBuf::from("hello.wav"))
        );
    }

    #[test]
    fn stdout_explicitly_writes_to_pipe() {
        let cli = Cli::try_parse_from([
            "lvdou-speech-core",
            "--model",
            "model.lvd",
            "--pinyin",
            "--stdout",
            "ni3 hao3",
        ])
        .unwrap();
        assert_eq!(cli.output_mode(), OutputMode::Stdout);
    }

    #[test]
    fn output_and_stdout_conflict() {
        assert!(Cli::try_parse_from([
            "lvdou-speech-core",
            "--model",
            "model.lvd",
            "--pinyin",
            "--output",
            "hello.wav",
            "--stdout",
            "ni3 hao3"
        ])
        .is_err());
    }
}
