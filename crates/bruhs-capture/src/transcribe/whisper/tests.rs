use super::*;

#[test]
fn digital_silence_needs_no_model_and_produces_no_segments() {
    let model = Path::new("/not-a-model-for-the-silence-regression-test.bin");
    let result = transcribe_samples(model, &[0.0; 16_000], Some("en"), |_| {
        panic!("digital silence must not publish an invented segment")
    });
    assert!(
        result.is_ok(),
        "digital silence should bypass inference: {result:?}"
    );
    assert!(result.unwrap().is_empty());
}

#[test]
fn quiet_nonzero_audio_is_not_classified_as_digital_silence() {
    let model = Path::new("/not-a-model-for-the-silence-regression-test.bin");
    let result = transcribe_samples(model, &[f32::MIN_POSITIVE; 16_000], Some("en"), |_| {});
    assert!(matches!(result, Err(WhisperError::Init(_))));
}

#[test]
fn centiseconds_become_milliseconds_and_clamp() {
    assert_eq!(centiseconds_to_ms(0), 0);
    assert_eq!(centiseconds_to_ms(123), 1_230);
    assert_eq!(centiseconds_to_ms(-5), 0);
    assert_eq!(centiseconds_to_ms(i64::from(u32::MAX)), u32::MAX);
    assert_eq!(centiseconds_to_ms(i64::MAX), u32::MAX);
}

#[test]
fn whisper_error_display() {
    let e = WhisperError::Init("model not found".into());
    assert!(format!("{e}").contains("whisper init"));
}
