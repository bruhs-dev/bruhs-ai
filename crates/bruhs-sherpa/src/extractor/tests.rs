use super::*;
use std::path::Path;

#[test]
fn the_linked_library_is_the_pinned_release() {
    assert_eq!(linked_version(), Some(crate::SHERPA_ONNX_VERSION));
}

#[test]
fn config_defaults_match_what_sherpa_rs_passed() {
    let config = ExtractorConfig::new("/m.onnx");
    assert_eq!(config.model, Path::new("/m.onnx"));
    assert_eq!(config.num_threads.get(), 1);
    assert!(!config.debug);
    assert_eq!(PROVIDER, c"cpu");
}

#[test]
fn a_missing_model_fails_before_reaching_sherpa() {
    let missing = Path::new("/nonexistent/bruhs-sherpa/model.onnx");
    let error = EmbeddingExtractor::new(&ExtractorConfig::new(missing)).unwrap_err();
    assert!(matches!(&error, Error::ModelNotFound(path) if path == missing));
    assert!(error.to_string().contains("model.onnx"), "{error}");
}

#[test]
fn a_directory_is_not_a_model() {
    // A directory must never reach ONNX Runtime, which aborts the
    // process on a model it cannot parse.
    let dir = std::env::temp_dir();
    let error = EmbeddingExtractor::new(&ExtractorConfig::new(&dir)).unwrap_err();
    assert!(matches!(error, Error::ModelNotFound(_)));
}

#[test]
fn errors_read_as_sentences() {
    let error = Error::TooLittleAudio {
        samples: 0,
        sample_rate: 16_000,
    };
    assert_eq!(
        error.to_string(),
        "too little audio for an embedding (0 samples at 16000 Hz)"
    );
    assert_eq!(
        Error::InvalidSampleRate(0).to_string(),
        "0 Hz is not a usable sample rate"
    );
}

/// The model bruhs-capture downloads, when a test run points at it:
/// `BRUHS_SHERPA_TEST_MODEL=/path/to/3dspeaker_….onnx cargo test -p
/// bruhs-sherpa -- --ignored`.
fn test_model() -> Option<PathBuf> {
    std::env::var_os("BRUHS_SHERPA_TEST_MODEL").map(PathBuf::from)
}

#[test]
#[ignore = "needs BRUHS_SHERPA_TEST_MODEL (a speaker-embedding .onnx)"]
fn embeds_with_the_real_model() {
    let Some(model) = test_model() else {
        panic!("set BRUHS_SHERPA_TEST_MODEL");
    };
    let mut extractor = EmbeddingExtractor::new(&ExtractorConfig::new(model)).unwrap();
    assert_eq!(extractor.dim(), 512, "3D-Speaker CAM++ embeds to 512");

    // Two seconds of a 440 Hz tone, as the old sherpa_spike example used.
    let tone: Vec<f32> = (0..32_000_u16)
        .map(|i| (f32::from(i) / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.3)
        .collect();
    let first = extractor.embed(&tone, 16_000).unwrap();
    assert_eq!(first.len(), extractor.dim());
    assert!(first.iter().all(|v| v.is_finite()));
    assert!(first.iter().map(|v| v * v).sum::<f32>() > 0.0);
    // Deterministic, and each call starts from a fresh stream.
    assert_eq!(extractor.embed(&tone, 16_000).unwrap(), first);

    assert!(matches!(
        extractor.embed(&[], 16_000),
        Err(Error::TooLittleAudio { samples: 0, .. })
    ));
    assert!(matches!(
        extractor.embed(&tone, 0),
        Err(Error::InvalidSampleRate(0))
    ));
    // Resampled inside sherpa-onnx rather than rejected.
    let at_8k: Vec<f32> = tone.iter().step_by(2).copied().collect();
    assert_eq!(extractor.embed(&at_8k, 8_000).unwrap().len(), 512);
}
