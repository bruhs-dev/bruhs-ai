use super::*;
use bruhs_models::num::ToIntSaturating;
use wav::{SampleFormat, WavSpec};

fn write_test_wav(path: &Path, sample_rate: u32, channels: u16, samples: &[i16]) {
    let spec = WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut w = crate::wav_file::create(path, spec).unwrap();
    for &s in samples {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
fn decode_passes_through_16k_mono() {
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "bruhs-decode-test-{}.wav",
        bruhs_models::Uuid::new_v4()
    ));
    write_test_wav(&path, 16_000, 1, &[1000, -1000, 2000, -2000, 0, 0]);
    let out = decode_wav_to_whisper_input(&path).unwrap();
    assert_eq!(out.len(), 6);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn decode_mixes_stereo_to_mono() {
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "bruhs-decode-stereo-{}.wav",
        bruhs_models::Uuid::new_v4()
    ));
    // Each stereo frame: L=+N, R=-N → average = 0
    write_test_wav(&path, 16_000, 2, &[10, -10, 100, -100, 1000, -1000, 0, 0]);
    let out = decode_wav_to_whisper_input(&path).unwrap();
    assert_eq!(out.len(), 4);
    for &s in &out {
        assert!(s.abs() < 0.001, "expected ~0 after stereo mix, got {s}");
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn decode_resamples_48k_to_16k() {
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "bruhs-decode-48k-{}.wav",
        bruhs_models::Uuid::new_v4()
    ));
    let samples: Vec<i16> = (0..480)
        .map(|i| ((i.to_f32_lossy() * 0.5).sin() * 1000.0).to_i16_saturating())
        .collect();
    write_test_wav(&path, 48_000, 1, &samples);
    let out = decode_wav_to_whisper_input(&path).unwrap();
    let expected = 480 / 3; // 160
    let tolerance = expected; // up to one chunk of slack
    assert!(
        out.len().abs_diff(expected) <= tolerance,
        "expected ~{expected} samples, got {}",
        out.len()
    );
    let _ = std::fs::remove_file(&path);
}
