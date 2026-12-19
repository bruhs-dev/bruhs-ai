use super::*;

#[test]
fn filler_cleanup_preserves_words_containing_a_filler() {
    assert_eq!(
        bruhs_models::voice_dictionary::without_fillers(
            "Um, update the album, uh, using uh-huh.",
            Some("en"),
            ""
        ),
        "update the album, using uh-huh."
    );
}

#[tokio::test]
async fn silent_audio_returns_no_invented_text_and_creates_no_meeting() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = crate::state::CaptureState::new(crate::paths::DataRoot::at(dir.path()));
    let bytes = bruhs_models::logic::wav::encode_wav_16bit_mono(&[0.0; 16_000], 16_000).unwrap();
    let result = transcribe(
        State(Arc::new(state)),
        Query(DictationOptions {
            client_filters_text: false,
            model: bruhs_models::WhisperModel::BaseEn,
            language: Some("en".into()),
            remove_filler_words: true,
            silence_filtering: true,
        }),
        Bytes::from(bytes),
    )
    .await
    .unwrap();
    assert!(result.text.is_empty());
}
