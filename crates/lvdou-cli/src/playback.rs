use anyhow::{Context, Result};
use lvdou_core::Audio;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, Player};
use std::num::{NonZeroU16, NonZeroU32};

pub fn play(audio: &Audio) -> Result<()> {
    let sample_rate = NonZeroU32::new(audio.sample_rate)
        .with_context(|| format!("无效的采样率：{}", audio.sample_rate))?;
    let channels = NonZeroU16::new(1).expect("单声道声道数非零");
    let mut sink = DeviceSinkBuilder::open_default_sink().context(
        "无法打开默认音频输出设备；可以使用 --output 保存文件，或使用 --stdout 输出到标准输出",
    )?;
    sink.log_on_drop(false);
    let player = Player::connect_new(sink.mixer());
    let source = SamplesBuffer::new(channels, sample_rate, audio.samples.clone());
    player.append(source);
    player.sleep_until_end();
    Ok(())
}
