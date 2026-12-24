use super::*;
use crate::chat::MicrophoneLevel;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) sampled: Mutex<Vec<VoiceSettings>>,
}

impl VoiceDevices for Fake {
    fn microphones(&self) -> Result<Vec<String>, String> {
        Ok(vec!["Desk mic".into(), "USB".into()])
    }
    fn record(
        &self,
        order: &[Option<String>],
        level: &MicrophoneLevel,
        _: mpsc::Receiver<bool>,
    ) -> Result<TestRecording, String> {
        level.peak_percent.store(50, Ordering::Relaxed);
        Ok(TestRecording {
            duration_ms: 2_400,
            audio: Arc::new(order.to_vec()),
        })
    }
    fn play(&self, recording: &TestRecording, _: mpsc::Receiver<()>) -> Result<(), String> {
        recording
            .audio
            .downcast_ref::<Vec<Option<String>>>()
            .map(drop)
            .ok_or_else(|| "not a test recording".into())
    }
    fn transcribe_sample(&self, settings: &VoiceSettings, _: &str) -> Result<String, String> {
        self.sampled.lock().unwrap().push(settings.clone());
        Ok(format!("pear in {}", settings.destination.name()))
    }
}

fn page() -> (Session<Sidebar>, Arc<Fake>) {
    let mut model = Sidebar::fixture();
    let fake = Arc::new(Fake::default());
    model.dock.voice.attach(None, Some(fake.clone()));
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    assert_eq!(ui.take_focus(), Some(LINK));
    settle(&mut ui);
    (ui, fake)
}

fn settle(ui: &mut Session<Sidebar>) {
    for request in ui.take_requests() {
        if request.delay().is_some() {
            continue;
        }
        if let Some(done) = request.run() {
            assert!(ui.complete(done));
        }
    }
}

fn caption(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).unwrap().control.name().to_owned()
}

fn choose(ui: &mut Session<Sidebar>, picker: &'static str, title: &str) {
    assert!(ui.input(picker, Input::Activate));
    assert_eq!(ui.take_focus(), Some(CHOICES));
    let Control::List { rows, .. } = &ui.node(CHOICES).unwrap().control else {
        panic!("expected choices")
    };
    let id = rows
        .items()
        .iter()
        .find(|item| item.label.as_ref() == title)
        .unwrap_or_else(|| panic!("no choice {title}"))
        .id;
    assert!(ui.input(CHOICES, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(picker));
}

#[test]
fn voice_link_follows_keyboard_shortcuts_and_shows_the_desktop_defaults() {
    let (ui, _) = page();
    assert_eq!(caption(&ui, "dock-title"), TITLE);
    let keyboard = ui.node(keyboard::LINK).unwrap().bounds;
    let voice = ui.node(LINK).unwrap().bounds;
    assert!(voice.y > keyboard.y && voice.y < ui.node("settings-inbox").unwrap().bounds.y);
    assert_eq!(caption(&ui, "settings-voice-microphone"), "System default");
    assert_eq!(caption(&ui, "settings-voice-shortcut-mode"), "Auto");
    assert_eq!(caption(&ui, "settings-voice-destination"), "Local Whisper");
    assert_eq!(caption(&ui, "settings-voice-model"), "Base (English)");
    assert_eq!(caption(&ui, "settings-voice-language"), "Auto (English)");
    assert_eq!(caption(&ui, "voice-edit-shortcut"), "Set shortcut");
    for key in [
        "voice-test-mic",
        "voice-transcription-options",
        "voice-dictionaries",
        "voice-cleanup",
    ] {
        assert!(ui.node(key).is_some(), "missing {key}");
    }
}

#[test]
fn voice_without_devices_has_no_page() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.node(LINK).is_none());
    ui.dispatch(crate::dock::settings::edit(
        crate::dock::settings::Edit::Section(VOICE),
    ));
    assert_eq!(caption(&ui, "dock-title"), "Appearance");
}

#[test]
fn voice_pickers_change_the_settings_dictation_reads_and_restore_focus() {
    let (mut ui, _) = page();
    choose(&mut ui, "settings-voice-shortcut-mode", "Hold to talk");
    choose(&mut ui, "settings-voice-microphone", "USB");
    choose(
        &mut ui,
        "settings-voice-model",
        "Large v3 Turbo (multilingual), best, big download (1600 MB)",
    );
    choose(&mut ui, "settings-voice-language", "French");
    let voice = &ui.model().dock.voice;
    assert!(voice.customized);
    let s = &voice.settings;
    assert_eq!(s.shortcut_mode, ShortcutMode::Hold);
    assert_eq!(s.ordered_microphones(), [Some("USB".into()), None]);
    assert_eq!(s.model, WhisperModel::LargeV3Turbo);
    assert_eq!(s.effective_language().as_deref(), Some("fr"));
    assert_eq!(caption(&ui, "settings-voice-language"), "French");
    choose(
        &mut ui,
        "settings-voice-model",
        "Base (English), balanced, default (150 MB)",
    );
    assert_eq!(
        caption(&ui, "settings-voice-language"),
        "English (French unavailable)"
    );
    choose(&mut ui, "settings-voice-destination", "Off");
    assert!(ui.node("settings-voice-model").is_none());
    assert!(ui.node("settings-voice-language").is_none());
    assert!(ui.node("voice-transcription-options").is_none());
    assert_eq!(ui.model().dock.voice.settings.destination, Destination::Off);
}

#[test]
fn voice_picker_escape_returns_without_changing_anything() {
    let (mut ui, _) = page();
    assert!(ui.input("settings-voice-shortcut-mode", Input::Activate));
    assert_eq!(ui.take_focus(), Some(CHOICES));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("settings-voice-shortcut-mode"));
    assert!(!ui.model().dock.voice.customized);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn microphone_test_records_plays_and_discards_on_the_chosen_input() {
    let (mut ui, _) = page();
    choose(&mut ui, "settings-voice-microphone", "Desk mic");
    assert!(ui.input("voice-test-mic", Input::Activate));
    assert_eq!(ui.take_focus(), Some("voice-mic-stop"));
    assert!(ui.node("voice-mic-progress").is_some());
    assert!(ui.input("voice-mic-stop", Input::Activate));
    settle(&mut ui);
    assert_eq!(caption(&ui, "voice-mic-length"), "Recorded 2.4 s");
    let recording = ui.model().dock.voice.page.test.recording.clone().unwrap();
    assert_eq!(
        recording.audio.downcast_ref::<Vec<Option<String>>>(),
        Some(&vec![Some("Desk mic".to_owned()), None])
    );
    assert!(ui.input("voice-mic-play", Input::Activate));
    assert_eq!(caption(&ui, "voice-mic-play"), "Stop playback");
    settle(&mut ui);
    assert_eq!(caption(&ui, "voice-mic-play"), "Play recording");
    assert!(ui.input("voice-mic-discard", Input::Activate));
    assert!(ui.node("voice-mic-play").is_none());
    assert_eq!(ui.take_focus(), Some("voice-test-mic"));
}

#[test]
fn leaving_voice_cancels_a_running_microphone_test() {
    let (mut ui, _) = page();
    assert!(ui.input("voice-test-mic", Input::Activate));
    assert!(ui.model().dock.voice.page.test.busy());
    assert!(ui.input(keyboard::LINK, Input::Activate));
    assert!(!ui.model().dock.voice.page.test.busy());
    assert!(ui.input(LINK, Input::Activate));
    assert!(ui.node("voice-mic-progress").is_none());
}

#[test]
fn transcription_options_switch_and_test_the_current_settings() {
    let (mut ui, fake) = page();
    assert!(ui.input("voice-transcription-options", Input::Activate));
    assert_eq!(ui.take_focus(), Some(BACK));
    assert!(ui.input(SWITCHES, Input::Check(STREAMING, true)));
    assert!(ui.input(SWITCHES, Input::Check(SILENCE, true)));
    assert!(ui.model().dock.voice.settings.streaming);
    assert!(ui.model().dock.voice.settings.silence_filtering);
    assert!(ui.input("voice-test-model", Input::Activate));
    settle(&mut ui);
    assert_eq!(caption(&ui, "voice-test-result"), "pear in Local Whisper");
    assert!(fake.sampled.lock().unwrap()[0].streaming);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("voice-transcription-options"));
}

#[test]
fn custom_dictionary_adds_aliases_and_removes_words() {
    let (mut ui, _) = page();
    assert!(ui.input("voice-dictionaries", Input::Activate));
    assert!(ui.input("voice-words", Input::Edit("Bruhs, Peel".into())));
    assert!(ui.input("voice-add-words", Input::Activate));
    let words: Vec<_> = ui
        .model()
        .dock
        .voice
        .settings
        .dictionary
        .0
        .keys()
        .cloned()
        .collect();
    assert_eq!(words, ["Bruhs", "Peel"]);
    assert!(ui.input(TERMS, Input::Open(0)));
    assert_eq!(ui.take_focus(), Some("voice-alias"));
    assert!(ui.input("voice-alias", Input::Edit("bros".into())));
    assert!(
        ui.input("voice-alias", Input::Activate) || ui.input("voice-add-alias", Input::Activate)
    );
    assert_eq!(
        ui.model().dock.voice.settings.dictionary.0["Bruhs"],
        ["bros"]
    );
    assert!(ui.input("voice-remove-term", Input::Activate));
    let words: Vec<_> = ui
        .model()
        .dock
        .voice
        .settings
        .dictionary
        .0
        .keys()
        .cloned()
        .collect();
    assert_eq!(words, ["Peel"]);
}

#[test]
fn transcript_cleanup_switches_and_fields_are_bounded() {
    let (mut ui, _) = page();
    assert!(ui.input("voice-cleanup", Input::Activate));
    assert!(ui.node("voice-correction-cue").is_none());
    assert!(ui.input(SWITCHES, Input::Check(FILLERS, true)));
    assert!(ui.input(SWITCHES, Input::Check(CLEANUP, true)));
    assert!(ui.input("voice-cleanup-custom", Input::Activate));
    assert!(ui.input(
        "voice-cleanup-instructions",
        Input::Edit("Keep my punctuation.".into())
    ));
    assert!(ui.input("voice-correction-cue", Input::Edit("x".repeat(80))));
    let s = &ui.model().dock.voice.settings;
    assert!(s.remove_filler_words && s.cleanup.enabled && s.cleanup.custom);
    assert_eq!(s.cleanup.instructions, "Keep my punctuation.");
    assert_eq!(s.cleanup.correction_cue.chars().count(), CUE_LIMIT);
}

#[test]
fn dictation_shortcut_opens_its_keyboard_binding() {
    let (mut ui, _) = page();
    assert!(ui.input("voice-edit-shortcut", Input::Activate));
    assert_eq!(caption(&ui, "dock-title"), keyboard::TITLE);
    assert_eq!(ui.take_focus(), Some("keyboard-record"));
}

#[test]
fn voice_settings_search_opens_the_page() {
    let (mut ui, _) = page();
    assert!(ui.input(keyboard::LINK, Input::Activate));
    ui.dispatch(crate::dock::settings::edit(
        crate::dock::settings::Edit::Find,
    ));
    assert!(ui.input("settings-search", Input::Edit("microphone".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(caption(&ui, "dock-title"), TITLE);
}

#[test]
fn desktop_profile_settings_import_with_the_same_meaning() {
    let saved = serde_json::json!({
        "model": "small_en",
        "language": "de",
        "microphone": "USB",
        "microphone_order": ["USB", null],
        "shortcut_mode": "toggle",
        "destination": {"cloud": "openai"},
        "transcription_environment": "remote",
        "cleanup": {"enabled": true, "correction_cue": "scratch"},
        "remote_model": "",
        "openrouter_model": "",
        "silence_filtering": true,
        "streaming": false,
        "remove_filler_words": true,
        "dictionary": {"Bruhs": ["bros"]},
        "project_dictionaries": {}
    });
    let s: VoiceSettings = serde_json::from_value(saved).unwrap();
    assert_eq!(s.model, WhisperModel::SmallEn);
    assert_eq!(s.shortcut_mode, ShortcutMode::Toggle);
    assert_eq!(
        s.destination,
        Destination::Cloud(bruhs_models::cloud_speech::Provider::OpenAi)
    );
    assert_eq!(s.ordered_microphones(), [Some("USB".into()), None]);
    assert!(s.cleanup.enabled && !s.cleanup.custom);
    assert_eq!(s.cleanup.correction_cue, "scratch");
    assert!(s.silence_filtering && s.remove_filler_words);
    assert_eq!(s.dictionary.0["Bruhs"], ["bros"]);
    let round: VoiceSettings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(round, s);
    let old: VoiceSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(old, VoiceSettings::default());
    assert_eq!(old.cleanup.correction_cue, "sorry");
}

#[test]
fn imported_settings_never_replace_settings_changed_in_peel() {
    let mut voice = Voice::default();
    let imported = VoiceSettings {
        shortcut_mode: ShortcutMode::Toggle,
        ..Default::default()
    };
    voice.attach(Some(imported.clone()), None);
    assert_eq!(voice.settings, imported);
    assert!(voice.saved().is_none());
    let mut voice = Voice::default();
    voice.restore(Some(VoiceSettings {
        shortcut_mode: ShortcutMode::Hold,
        ..Default::default()
    }));
    voice.attach(Some(imported), None);
    assert_eq!(voice.settings.shortcut_mode, ShortcutMode::Hold);
    assert!(voice.saved().is_some());
}

fn scrolling(width: f64, height: f64) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model
        .dock
        .voice
        .attach(None, Some(Arc::new(Fake::default())));
    let mut ui = Session::with_scroll_areas(model, width, height);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    settle(&mut ui);
    ui
}

#[test]
#[cfg(target_os = "macos")]
fn voice_page_scrolls_instead_of_squeezing_its_rows() {
    let ui = scrolling(800., 700.);
    for (key, line) in [
        ("voice-microphone-title", 19.5),
        ("voice-row-shortcut", 20.),
        ("voice-row-destination", 20.),
        ("voice-row-language", 20.),
    ] {
        let height = ui.node(key).unwrap().bounds.height;
        assert!(
            (height - line).abs() < 0.01,
            "{key} is {height} points tall"
        );
    }
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "settings-voice-scroll")
        .expect("the Voice page scrolls");
    assert!(area.content_height > area.viewport.height);
}

#[test]
#[cfg(target_os = "macos")]
fn voice_rows_put_controls_below_their_text_in_a_narrow_page() {
    for (width, stacked) in [(1280., false), (914., false), (913., true), (800., true)] {
        let ui = scrolling(width, 900.);
        let title = ui.node("voice-row-destination").unwrap().bounds;
        let control = ui.node("settings-voice-destination").unwrap().bounds;
        assert_eq!(
            control.y >= title.y + title.height,
            stacked,
            "{width}: {title:?} {control:?}"
        );
        if stacked {
            assert!((control.x - title.x).abs() <= 3., "{title:?} {control:?}");
        }
    }
}

#[test]
fn selects_without_an_icon_start_their_text_at_the_field_edge() {
    let (ui, _) = page();
    let plain = ui.node("settings-voice-destination").unwrap().bounds;
    let icon = ui.node("settings-voice-model").unwrap().bounds;
    assert!((plain.x - icon.x).abs() < 0.01, "{plain:?} {icon:?}");
}

#[test]
#[cfg(target_os = "macos")]
fn voice_menus_keep_their_width_when_the_text_beside_them_is_narrow() {
    for (width, lines) in [(1280., 3.), (960., 3.), (700., 5.)] {
        let ui = scrolling(width, 900.);
        let bounds = |key| ui.node(key).unwrap().bounds;
        let title = bounds("voice-row-shortcut-mode");
        let detail = bounds("voice-row-shortcut-mode-detail");
        let menu = bounds("settings-voice-shortcut-mode");
        assert_eq!(menu.width.round(), 318., "the menu is squeezed at {width}");
        assert!(detail.x + detail.width <= menu.x, "{detail:?} {menu:?}");
        assert!((title.x - bounds("voice-row-shortcut").x).abs() < 0.01);
        assert_eq!(detail.height, 20. * lines, "the text is cut at {width}");
    }
}
