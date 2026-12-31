use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "models/lvdou-89kb.lvd".into()),
    );
    let out = std::env::args()
        .nth(2)
        .unwrap_or_else(|| ".temp/rust.wav".into());
    if let Some(parent) = std::path::Path::new(&out).parent() {
        fs::create_dir_all(parent)?;
    }
    let model = lvdou_core::Model::from_file(path)?;
    let audio = model.synthesize_pinyin(
        "zao3 shang4 hao3 _ jin1 tian1 tian1 qi4 zhen1 bu2 cuo4 _",
        1.0,
        lvdou_core::DEFAULT_SEED,
    )?;
    fs::write(out, audio.to_wav_bytes())?;
    println!("{}", audio.samples.len());
    Ok(())
}
