use anyhow::Result;
use lvdou_core::Audio;

#[cfg(feature = "playback")]
const PLAYBACK_DRAIN_MS: usize = 500;

#[cfg(feature = "playback")]
fn playback_samples(audio: &Audio) -> Vec<f32> {
    let drain_samples = (audio.sample_rate as usize).saturating_mul(PLAYBACK_DRAIN_MS) / 1_000;
    let mut samples = Vec::with_capacity(audio.samples.len().saturating_add(drain_samples));
    samples.extend_from_slice(&audio.samples);
    samples.resize(samples.len().saturating_add(drain_samples), 0.0);
    samples
}

#[cfg(feature = "playback")]
pub fn play(audio: &Audio) -> Result<()> {
    use anyhow::Context;
    use rodio::buffer::SamplesBuffer;
    use rodio::{DeviceSinkBuilder, Player};
    use std::num::{NonZeroU16, NonZeroU32};

    let sample_rate = NonZeroU32::new(audio.sample_rate)
        .with_context(|| format!("无效的采样率：{}", audio.sample_rate))?;
    let channels = NonZeroU16::new(1).expect("单声道声道数非零");
    let mut sink = DeviceSinkBuilder::open_default_sink().context(
        "无法打开默认音频输出设备；可以使用 --output 保存文件，或使用 --stdout 输出到标准输出",
    )?;
    sink.log_on_drop(false);
    let player = Player::connect_new(sink.mixer());
    let source = SamplesBuffer::new(channels, sample_rate, playback_samples(audio));
    player.append(source);
    player.sleep_until_end();
    Ok(())
}

#[cfg(not(feature = "playback"))]
pub fn play(_audio: &Audio) -> Result<()> {
    anyhow::bail!("此构建未启用音频播放；请使用 --output 保存文件，或使用 --stdout 输出到标准输出")
}

#[cfg(all(test, feature = "playback"))]
mod tests {
    use super::*;

    #[test]
    fn playback_buffer_appends_only_silence_to_a_copy() {
        let audio = Audio {
            sample_rate: 24_000,
            samples: vec![0.25, -0.5, 0.75],
        };

        let playback = playback_samples(&audio);

        assert_eq!(playback.len(), audio.samples.len() + 12_000);
        assert_eq!(&playback[..audio.samples.len()], audio.samples.as_slice());
        assert!(playback[audio.samples.len()..]
            .iter()
            .all(|sample| *sample == 0.0));
        assert_eq!(audio.samples, [0.25, -0.5, 0.75]);
    }
}
