use super::push_mono;
use std::sync::{Arc, Mutex};

#[test]
fn cloud_speech_keeps_language_intent_when_switching_models() {
    use super::{Destination, DictationPreferences};
    use bruhs_models::{cloud_speech::Provider, WhisperModel};
    let mut prefs = DictationPreferences {
        destination: Destination::Cloud(Provider::OpenRouter),
        model: WhisperModel::LargeV3Turbo,
        openrouter_model: "cohere/transcribe-2".into(),
        language: Some("ja".into()),
        ..Default::default()
    };
    assert_eq!(prefs.options().language.as_deref(), Some("ja"));
    prefs.openrouter_model = "nvidia/parakeet-tdt-0.6b-v3".into();
    assert!(!prefs.accepts_language("ja"));
    assert_eq!(prefs.options().language, None);
    prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(prefs.language.as_deref(), Some("ja"));
    prefs.destination = Destination::Cloud(Provider::Xai);
    assert_eq!(prefs.options().language.as_deref(), Some("ja"));
    prefs.language = Some("fil".into());
    assert_eq!(prefs.options().language.as_deref(), Some("fil"));
    prefs.destination = Destination::Local;
    assert_eq!(prefs.options().language, None);
    assert!(!prefs.accepts_language("fil"));
    prefs.destination = Destination::Cloud(Provider::Xai);
    assert_eq!(prefs.options().language.as_deref(), Some("fil"));
    prefs.language = Some("yue".into());
    prefs.destination = Destination::Cloud(Provider::OpenAi);
    assert_eq!(prefs.options().language.as_deref(), Some("yue"));
    prefs.destination = Destination::Compatible;
    prefs.language = Some("pt-BR".into());
    assert_eq!(prefs.options().language.as_deref(), Some("pt-BR"));
}

#[test]
fn language_intent_survives_cloud_and_english_only_models() {
    use super::{Destination, DictationPreferences};
    use bruhs_models::{cloud_speech::Provider, WhisperModel};
    let mut prefs = DictationPreferences {
        model: WhisperModel::LargeV3Turbo,
        language: Some("cy".into()),
        ..Default::default()
    };
    assert_eq!(prefs.options().language.as_deref(), Some("cy"));
    prefs.destination = Destination::Cloud(Provider::OpenAi);
    assert_eq!(prefs.options().language.as_deref(), Some("cy"));
    for provider in [Provider::Xai, Provider::OpenRouter] {
        prefs.destination = Destination::Cloud(provider);
        assert!(prefs.options().language.is_none());
    }
    prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    prefs.destination = Destination::Local;
    prefs.model = WhisperModel::BaseEn;
    assert_eq!(prefs.options().language.as_deref(), Some("en"));
    prefs.model = WhisperModel::LargeV3Turbo;
    assert_eq!(prefs.options().language.as_deref(), Some("cy"));
}

#[test]
fn saved_microphones_preserve_order_and_fall_back_when_disconnected() {
    use super::{preferred_input, DictationPreferences};
    let mut prefs: DictationPreferences = serde_json::from_str(r#"{"microphone":"USB"}"#).unwrap();
    let usb = Some("USB".to_owned());
    let headset = Some("Headset".to_owned());
    assert_eq!(prefs.ordered_microphones(), [usb.clone(), None]);
    prefs.set_microphone_order(vec![usb, headset, None]);
    let order = prefs.ordered_microphones();
    assert_eq!(preferred_input(&order, |id| id == "Headset", true), Some(1));
    assert_eq!(preferred_input(&order, |_| false, true), Some(2));
    assert_eq!(preferred_input(&order, |_| false, false), None);
    let restored: DictationPreferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(restored.ordered_microphones(), order);
}

#[test]
fn push_mono_averages_interleaved_channels() {
    let sink = Arc::new(Mutex::new(Vec::new()));
    push_mono(&sink, [1.0, 0.0, 0.5, 0.5, 0.2].into_iter(), 2);
    assert_eq!(*sink.lock().unwrap(), vec![0.5, 0.5]);
}
