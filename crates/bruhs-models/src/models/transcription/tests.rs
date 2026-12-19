use super::*;

#[test]
fn saved_remote_choice_survives_reload_and_local_needs_no_remote_model() {
    let mut settings: TranscriptionSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.provider, TranscriptionProvider::LocalWhisper);
    assert!(settings.validate().is_ok());
    settings.provider = TranscriptionProvider::OpenAiCompatible;
    assert!(settings.validate().is_err());
    settings.remote_model = "whisper-large-v3-turbo".into();
    let restored: TranscriptionSettings =
        serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
    assert_eq!(restored, settings);
    assert!(restored.validate().is_ok());
}

#[test]
fn unknown_provider_and_control_characters_cannot_become_a_local_fallback() {
    assert!(serde_json::from_str::<TranscriptionSettings>(
        r#"{"provider":"unknown","remote_model":"model"}"#
    )
    .is_err());
    for model in ["", "  ", "model\nother"] {
        assert!(TranscriptionSettings {
            provider: TranscriptionProvider::OpenAiCompatible,
            remote_model: model.into(),
        }
        .validate()
        .is_err());
    }
}
