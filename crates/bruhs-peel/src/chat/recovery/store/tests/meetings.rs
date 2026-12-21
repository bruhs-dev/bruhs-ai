use super::*;
#[path = "recording.rs"]
mod recording;
use bruhs_models::api::{MeetingAudioAccess as Access, MeetingAudioMode as Mode};

fn open_settings(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-meetings", Input::Activate));
}

fn press(ui: &mut Session<Sidebar>, key: peel::Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

#[test]
fn meeting_settings_audio_choices_require_explicit_consent_and_ignore_canceled_replies() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let requests = calls.clone();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), move |model| {
        model.dock.meetings.audio = Some(Arc::new(move |mode| {
            requests.lock().unwrap().push(mode);
            Ok(Access {
                microphone: true,
                system_audio: false,
            })
        }));
    })
    .unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-auto-record");
    assert!(calls.lock().unwrap().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "meetings-auto-record");
    press(&mut ui, "meetings-audio-microphone");
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "meetings-cancel-audio");
    assert!(!ui.complete(old));
    assert!(ui.node("meetings-ask").is_none());
    press(&mut ui, "meetings-auto-record");
    press(&mut ui, "meetings-audio-both");
    step(&mut ui);
    assert!(ui.node("meetings-access-error").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
    press(&mut ui, "meetings-audio-microphone");
    step(&mut ui);
    press(&mut ui, "meetings-attendees-plus");
    press(&mut ui, "meetings-delay-minus");
    press(&mut ui, "meetings-ask");
    press(&mut ui, "meetings-detect");
    assert!(ui.node("meetings-automatic-warning").is_some());
    save(&mut ui);
    let saved = read(&path);
    let p = &saved["meeting_prefs"];
    assert_eq!(p["audio_mode"], "microphone_only");
    assert_eq!(
        p["auto_record"],
        json!({"enabled":true, "min_attendees":3, "stop_delay_secs":55,"prompt_before_starting":false,"audio_driven_enabled":true})
    );
    press(&mut ui, "meetings-auto-record");
    assert!(ui.node("meetings-ask").is_none());
    save(&mut ui);
    press(&mut ui, "meetings-auto-record");
    step(&mut ui);
    save(&mut ui);
    assert_eq!(read(&path)["meeting_prefs"], *p);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            Some(Mode::MicrophoneOnly),
            Some(Mode::MicrophoneAndSystem),
            Some(Mode::MicrophoneOnly),
            None
        ]
    );
}

#[test]
fn meeting_settings_remote_validation_speaker_controls_and_exclusions_survive_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["suppressed_events"] = json!(["z-event", "a-event"]);
    state["meeting_prefs"]["diarize"]["future"] = json!({"retain":1});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-provider");
    assert!(ui.node("meetings-server-warning").is_some());
    assert!(ui.input("meetings-models", Input::Open(1)));
    assert!(ui.node("meetings-model-error").is_some());
    assert!(ui.node("meetings-final-model").is_none());
    assert!(ui.input("meetings-server-model", Input::Edit("demo".into())));
    assert!(ui.node("meetings-model-error").is_none());
    press(&mut ui, "meetings-next-exclusion");
    press(&mut ui, "meetings-remove-exclusion");
    press(&mut ui, "meetings-max-plus");
    press(&mut ui, "meetings-threshold-minus");
    press(&mut ui, "meetings-video");
    press(&mut ui, "meetings-save-notes");
    press(&mut ui, "meetings-link");
    press(&mut ui, "meetings-separate");
    assert!(ui.node("meetings-max").is_none());
    assert!(ui.node("meetings-threshold").is_none());
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let p = &saved["meeting_prefs"];
    assert_eq!(
        p["transcription"],
        json!({"provider":"open_ai_compatible","remote_model":"demo"})
    );
    assert_eq!(p["suppressed_events"], json!(["a-event"]));
    assert_eq!(p["diarize"]["max_speakers"], 7);
    assert_eq!(
        p["diarize"]["cross_meeting_linking_threshold"],
        json!(0.7_f32)
    );
    assert_eq!(p["diarize"]["video_ocr_enabled"], true);
    assert_eq!(p["diarize"]["future"]["retain"], 1);
    assert_eq!(p["personality"]["extract_observations"], false);
    assert_eq!(p["auto_record"], state["meeting_prefs"]["auto_record"]);
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-server-model").is_some());
    assert!(ui.node("meetings-model-error").is_none());
    assert!(ui.node("meetings-max").is_none());
    assert!(ui.node("meetings-threshold").is_none());
}

#[test]
fn meeting_settings_invalid_or_read_only_stores_never_request_permissions_or_rewrite_prefs() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let owner = window(dir.path(), &path).unwrap();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |model| {
        model.dock.meetings.audio = Some(Arc::new(|_| panic!("read-only")))
    })
    .unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-read-only").is_some());
    assert!(!ui.input("meetings-auto-record", Input::Activate));
    assert!(!ui.input("meetings-provider", Input::Activate));
    assert!(ui.take_requests().is_empty());
    drop(ui);
    drop(owner);
    let mut state = read(&path);
    state["meeting_prefs"]["whisper_model"] = json!("later");
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-invalid").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.input("draft", Input::Edit("fresh".into())));
    save(&mut ui);
    assert_eq!(read(&path)["meeting_prefs"], state["meeting_prefs"]);
}

#[test]
fn meeting_settings_removal_retains_new_calendar_exclusions_saved_by_another_client() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["suppressed_events"] = json!(["day-off"]);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-remove-exclusion");
    state["meeting_prefs"]["suppressed_events"] = json!(["day-off", "private"]);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    save(&mut ui);
    assert_eq!(
        read(&path)["meeting_prefs"]["suppressed_events"],
        json!(["private"]),
        "Removing an old exclusion silently cleared a newer one"
    );
}

#[test]
fn meeting_settings_calendar_steps_clamp_and_commit_on_enter_or_blur() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["auto_record"]["enabled"] = json!(true);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.input("meetings-attendees", Input::Edit("51".into())));
    assert!(ui.input("meetings-attendees", Input::Blur));
    assert!(!ui.input("meetings-attendees-plus", Input::Activate));
    assert!(ui.input("meetings-delay", Input::Edit("604".into())));
    press(&mut ui, "meetings-delay");
    assert!(ui.input("meetings-delay", Input::Down));
    assert!(ui.input("meetings-attendees", Input::Down));
    assert!(ui.input("meetings-attendees", Input::Up));
    save(&mut ui);
    let saved = read(&path);
    let settings = &saved["meeting_prefs"]["auto_record"];
    assert_eq!(settings["min_attendees"], 50);
    assert_eq!(settings["stop_delay_secs"], 600);
}

#[test]
fn meeting_recording_manual_setup_keeps_automatic_recording_off() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let requests = calls.clone();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), move |model| {
        model.dock.meetings.audio = Some(Arc::new(move |mode| {
            requests.lock().unwrap().push(mode);
            Ok(Access {
                microphone: true,
                system_audio: false,
            })
        }));
    })
    .unwrap();
    open_settings(&mut ui);
    assert!(
        ui.input("meetings-setup-audio", Input::Activate),
        "Manual meeting audio requires enabling automatic recording"
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(calls.lock().unwrap().is_empty());
    press(&mut ui, "meetings-setup-audio");
    press(&mut ui, "meetings-audio-microphone");
    step(&mut ui);
    save(&mut ui);
    assert_eq!(*calls.lock().unwrap(), [Some(Mode::MicrophoneOnly)]);
    let state = read(&path);
    assert_eq!(state["meeting_prefs"]["audio_mode"], "microphone_only");
    assert_eq!(state["meeting_prefs"]["auto_record"]["enabled"], false);
    assert!(ui.node("meetings-ask").is_none());
    assert!(ui.take_requests().is_empty());
}
