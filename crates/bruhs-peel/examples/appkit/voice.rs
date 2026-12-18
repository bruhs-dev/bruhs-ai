use std::sync::{atomic::Ordering, mpsc::Receiver, Arc};

use bruhs_peel::chat::{MicrophoneLevel, TestRecording, VoiceDevices, VoiceSettings};

pub struct Microphones;

impl VoiceDevices for Microphones {
    fn microphones(&self) -> Result<Vec<String>, String> {
        Ok(vec!["Studio mic".into(), "USB headset".into()])
    }

    fn record(
        &self,
        _order: &[Option<String>],
        level: &MicrophoneLevel,
        stop: Receiver<bool>,
    ) -> Result<TestRecording, String> {
        level.peak_percent.store(40, Ordering::Relaxed);
        match stop.recv() {
            Ok(true) => Ok(TestRecording {
                duration_ms: 1200,
                audio: Arc::new(()),
            }),
            _ => Err("Microphone test cancelled.".into()),
        }
    }

    fn play(&self, _recording: &TestRecording, stop: Receiver<()>) -> Result<(), String> {
        let _ = stop.recv();
        Ok(())
    }

    fn transcribe_sample(&self, _settings: &VoiceSettings, _model: &str) -> Result<String, String> {
        Ok("Synthetic sample".into())
    }
}

const REACHABLE: [&str; 10] = [
    "settings-voice-microphone",
    "voice-test-mic",
    "voice-edit-shortcut",
    "settings-voice-shortcut-mode",
    "settings-voice-destination",
    "settings-voice-model",
    "settings-voice-language",
    "voice-transcription-options",
    "voice-dictionaries",
    "voice-cleanup",
];

fn focused(window: &objc2_app_kit::NSWindow) -> String {
    window
        .firstResponder()
        .and_then(|responder| responder.downcast::<objc2_app_kit::NSView>().ok())
        .and_then(|view| objc2_app_kit::NSAccessibility::accessibilityIdentifier(&*view))
        .map(|id| id.to_string())
        .unwrap_or_default()
}

pub fn check(window: &objc2_app_kit::NSWindow) {
    use super::mac::{control, enter, find_control, send_key};
    use objc2_app_kit::{NSAccessibility, NSEventModifierFlags};
    let plain = NSEventModifierFlags::empty();
    let mode = control(window, "settings-voice-shortcut-mode");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*mode)
            .expect("select label")
            .to_string(),
        "Shortcut behavior, Auto"
    );
    let mut seen = Vec::new();
    for _ in 0..40 {
        send_key(window, "\t", 48, plain);
        let key = focused(window);
        if REACHABLE.contains(&key.as_str()) && !seen.contains(&key) {
            seen.push(key);
        }
    }
    assert_eq!(seen.len(), REACHABLE.len(), "Tab reached only {seen:?}");
    assert!(window.makeFirstResponder(Some(&mode)));
    enter(window);
    assert!(
        find_control(window, "voice-choices").is_some(),
        "choices open"
    );
    assert!(find_control(window, "settings-voice-destination").is_none());
    send_key(window, "\u{1b}", 53, plain);
    assert_eq!(focused(window), "settings-voice-shortcut-mode");
    assert!(find_control(window, "voice-choices").is_none());
    println!("AppKit Voice settings keyboard reach, labels and Escape passed");
}
