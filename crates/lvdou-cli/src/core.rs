use anyhow::{Context, Result};
use clap::Parser;
use lvdou_audio::{encode_audio, AudioFormat};
use lvdou_core::{G2pModel, Model, DEFAULT_SEED};
use std::fs;
use std::io::Write;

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
    /// 输出格式：wav、pcm、mp3、flac、opus 或 aac
    #[arg(long, default_value = "wav")]
    format: String,
    /// 输出文件；省略时写入标准输出（二进制格式）
    #[arg(short, long, value_name = "FILE")]
    output: Option<std::path::PathBuf>,
    /// 要合成的文本
    #[arg(value_name = "TEXT")]
    text: String,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if !(0.25..=4.0).contains(&cli.speed) || !cli.speed.is_finite() {
        anyhow::bail!("--speed 必须在 0.25 到 4.0 之间");
    }
    let format = AudioFormat::parse(&cli.format)
        .with_context(|| format!("不支持的输出格式：{}", cli.format))?;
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
    let bytes = encode_audio(&audio, format)?;
    if let Some(path) = cli.output {
        fs::write(&path, &bytes).with_context(|| format!("写入 {} 失败", path.display()))?;
    } else {
        std::io::stdout().write_all(&bytes)?;
    }
    Ok(())
}
