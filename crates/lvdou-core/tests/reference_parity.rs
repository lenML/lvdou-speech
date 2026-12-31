//! Optional parity regression against the reference C++/WASM implementation.
//!
//! The real model is intentionally not committed. Set `LVDOU_MODEL` to a local
//! `lvdou-89kb.lvd` file, or place it at `models/lvdou-89kb.lvd`; otherwise this
//! test is skipped.

use std::path::PathBuf;

use lvdou_core::{Model, DEFAULT_SEED, SAMPLE_RATE};

const PINYIN: &str = "zao3 shang4 hao3 _ jin1 tian1 tian1 qi4 zhen1 bu2 cuo4 _";

fn local_model() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LVDOU_MODEL") {
        return Some(PathBuf::from(path));
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/lvdou-89kb.lvd");
    path.exists().then_some(path)
}

#[test]
fn matches_reference_length_and_waveform_envelope() {
    let Some(path) = local_model() else {
        return;
    };
    let model = Model::from_file(path).expect("load reference LVD2 model");
    let audio = model
        .synthesize_pinyin(PINYIN, 1.0, DEFAULT_SEED)
        .expect("synthesize reference phrase");

    // Reference C++/WASM output for this exact input and seed.
    assert_eq!(audio.sample_rate, SAMPLE_RATE);
    assert_eq!(audio.samples.len(), 61_696);

    let sum_squares = audio
        .samples
        .iter()
        .map(|sample| (*sample as f64) * (*sample as f64))
        .sum::<f64>();
    let rms = (sum_squares / audio.samples.len() as f64).sqrt();
    let peak = audio
        .samples
        .iter()
        .fold(0.0f32, |maximum, sample| maximum.max(sample.abs()));
    assert!((0.0568..0.0570).contains(&rms), "unexpected RMS: {rms}");
    assert!((0.4230..0.4235).contains(&peak), "unexpected peak: {peak}");

    // Reference int16 samples (from the C++ CLI) at fixed positions. A one-LSB
    // tolerance absorbs floating-point and rounding differences across builds.
    for (index, expected) in [
        (1_000usize, -1i16),
        (5_000, 1_591),
        (10_000, 3_768),
        (20_000, -221),
        (30_000, 349),
        (40_000, -17),
        (50_000, 1_651),
        (60_000, -1),
    ] {
        let actual = (audio.samples[index].clamp(-1.0, 1.0) * 32767.0).round() as i16;
        assert!(
            (actual as i32 - expected as i32).abs() <= 1,
            "sample {index}: actual {actual}, expected {expected}"
        );
    }
}
