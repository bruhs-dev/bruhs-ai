use super::*;
use bruhs_models::num::ToIntSaturating;
use std::path::Path;

#[test]
fn value_is_loaded_once_per_path() {
    let cache = LoadOnce::<u32>::default();
    let loads = std::cell::Cell::new(0);
    let load = |_: &Path| -> Result<u32, ()> {
        loads.set(loads.get() + 1);
        Ok(41)
    };
    for _ in 0..3 {
        let got = cache.with(Path::new("/model-a"), load, |value| {
            *value += 1;
            *value
        });
        assert!(got.is_ok());
    }
    assert_eq!(loads.get(), 1, "loaded on the first call only");
    assert_eq!(cache.with(Path::new("/model-a"), load, |v| *v), Ok(44));
    assert_eq!(cache.with(Path::new("/model-b"), load, |v| *v), Ok(41));
    assert_eq!(loads.get(), 2);
}

#[test]
fn failed_load_is_retried() {
    let cache = LoadOnce::<u32>::default();
    assert_eq!(
        cache.with(Path::new("/m"), |_| Err("offline"), |v| *v),
        Err("offline")
    );
    assert_eq!(
        cache.with(Path::new("/m"), |_| Ok::<_, &str>(7), |v| *v),
        Ok(7)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn wav_body_is_decoded_and_resampled_to_16k_mono() {
    let spec = bruhs_models::logic::wav::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: bruhs_models::logic::wav::SampleFormat::Int,
    };
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = bruhs_models::logic::wav::WavWriter::new(&mut bytes, spec).unwrap();
    for i in 0..48_000 {
        let s = ((i.to_f32_lossy() * 0.05).sin() * 8_000.0).to_i16_saturating();
        writer.write_sample(s).unwrap();
        writer.write_sample(s).unwrap();
    }
    writer.finalize().unwrap();
    let samples = decode_wav_bytes_to_f32_mono_16k(bytes.get_ref()).unwrap();
    assert_eq!(samples.len(), 16_000);

    let error = decode_wav_bytes_to_f32_mono_16k(b"not a wav").unwrap_err();
    assert_eq!(error.status(), StatusCode::BAD_REQUEST);
}
