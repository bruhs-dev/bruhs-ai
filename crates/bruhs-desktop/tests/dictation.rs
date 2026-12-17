#![cfg(any(feature = "gpui", feature = "peel-client"))]

use bruhs_desktop::voice_capture::{Destination, DictationPreferences};
use bruhs_models::cloud_speech::Provider;

#[test]
fn language_picker_matches_transcription_after_destination_change() {
    let mut prefs = DictationPreferences {
        destination: Destination::Cloud(Provider::Xai),
        language: Some("fil".into()),
        ..Default::default()
    };
    for destination in [prefs.destination, Destination::Local, prefs.destination] {
        prefs.destination = destination;
        assert_eq!(
            prefs.accepts_language("fil"),
            prefs.options().language.as_deref() == Some("fil")
        );
    }
    assert_eq!(prefs.language.as_deref(), Some("fil"));
}
