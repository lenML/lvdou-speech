use anyhow::{Context, Result};
use clap::Parser;
use lvdou_audio::{encode_audio, AudioFormat};
use lvdou_core::{Model, DEFAULT_SEED};
use std::fs;
use std::io::Write;

const MODEL: &[u8] = include_bytes!("../../../models/lvdou-89kb.lvd");
const G2P: &[u8] = include_bytes!("../../../models/g2p.zg2u");

#[derive(Parser, Debug)]
#[command(
    name = "lvdou-speech",
    version,
    about = "绿豆 TTS 单文件命令行合成器（内置模型，不可切换）"
)]
struct Cli {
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
    let model = Model::from_bytes(MODEL)
        .map_err(|error| anyhow::anyhow!("内置语音模型加载失败：{error}"))?;
    let g2p = lvdou_core::G2pModel::from_bytes(G2P)
        .map_err(|error| anyhow::anyhow!("内置 G2P 模型加载失败：{error}"))?;
    let reading = g2p
        .convert(&cli.text)
        .map_err(|error| anyhow::anyhow!("文本转拼音失败：{error}"))?;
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
