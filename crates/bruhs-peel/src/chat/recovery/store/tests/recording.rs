use super::*;
use crate::{MeetingRecorder, RecordingError as Error};
use bruhs_models::{
    api::{CaptureSession, MeetingAudioAccess, MeetingAudioMode},
    EpochMs, Meeting, MeetingPrefs, MeetingStatus, Uuid,
};

#[derive(Default)]
struct State {
    calls: Vec<&'static str>,
    active: Option<CaptureSession>,
    created: Option<Meeting>,
    ended: Vec<EpochMs>,
    denied: bool,
    reject_start: bool,
    lose_start: bool,
    fail_stop: bool,
    fail_save: bool,
}
#[derive(Default, Clone)]
struct Host(Arc<Mutex<State>>);

impl MeetingRecorder for Host {
    fn active(&self) -> Result<Option<CaptureSession>, Error> {
        let mut state = self.0.lock().unwrap();
        state.calls.push("status");
        Ok(state.active.clone())
    }
    fn create(&self, title: &str) -> Result<Meeting, Error> {
        let mut state = self.0.lock().unwrap();
        state.calls.push("create");
        let mut meeting = Meeting::new(title, 100.);
        meeting.id = "garden".into();
        state.created = Some(meeting.clone());
        drop(state);
        Ok(meeting)
    }
    fn start(&self, meeting: &Meeting, prefs: &MeetingPrefs) -> Result<CaptureSession, Error> {
        let mut state = self.0.lock().unwrap();
        state.calls.push("start");
        assert_eq!(prefs.audio_mode, Some(MeetingAudioMode::MicrophoneOnly));
        assert!(!prefs.auto_record.enabled);
        assert!(!prefs.diarize.video_ocr_enabled);
        if state.reject_start {
            return Err(Error::Rejected);
        }
        let session = CaptureSession {
            meeting_id: meeting.id.clone(),
            generation: Uuid::new_v4(),
        };
        state.active = Some(session.clone());
        if state.lose_start {
            Err(Error::Uncertain)
        } else {
            Ok(session)
        }
    }
    fn stop(&self, session: &CaptureSession) -> Result<EpochMs, Error> {
        let mut state = self.0.lock().unwrap();
        state.calls.push("stop");
        if std::mem::take(&mut state.fail_stop) || state.active.as_ref() != Some(session) {
            return Err(Error::Uncertain);
        }
        state.active = None;
        drop(state);
        Ok(EpochMs::new(150).unwrap())
    }
    fn finish(&self, id: &str, at: EpochMs) -> Result<Meeting, Error> {
        let mut state = self.0.lock().unwrap();
        state.calls.push("finish");
        state.ended.push(at);
        if std::mem::take(&mut state.fail_save) {
            return Err(Error::Uncertain);
        }
        let mut meeting = state.created.clone().unwrap();
        drop(state);
        assert_eq!(meeting.id, id);
        meeting.status = MeetingStatus::Ended;
        meeting.ended_at_ms = Some(at.as_f64());
        meeting.audio_path = Some("fixture-private-path".into());
        Ok(meeting)
    }
}
fn press(ui: &mut Session<Sidebar>, key: peel::Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn open(host: &Host, ready: bool) -> (bruhs_os::temp::TempDir, PathBuf, Session<Sidebar>) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_cache"]["future"] = json!("kept");
    if ready {
        state["meeting_prefs"]["audio_mode"] = json!("microphone_only");
    }
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let recorder = host.clone();
    let access = host.clone();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |model| {
        model.dock.library.source = Some(path.clone());
        model.dock.library.writable = true;
        model.dock.install_recording(
            Some(Arc::new(move |request| {
                let mut state = access.0.lock().unwrap();
                state.calls.push(if request.is_some() {
                    "permission"
                } else {
                    "preflight"
                });
                Ok(MeetingAudioAccess {
                    microphone: !state.denied,
                    system_audio: false,
                })
            })),
            Some(Arc::new(recorder)),
        );
    })
    .unwrap();
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(3)));
    step(&mut ui);
    assert!(ui.node("meeting-record").is_some());
    (dir, path, ui)
}

fn start(ui: &mut Session<Sidebar>) {
    press(ui, "meeting-record");
    assert!(ui.input(
        "meeting-recording-title",
        Input::Edit("  Garden planning  ".into())
    ));
    press(ui, "meeting-recording-start");
    assert!(ui.node("meeting-recording-start").is_none());
    step(ui);
}

#[test]
fn meeting_recording_setup_and_cancel_require_explicit_start_and_respect_denial() {
    let host = Host::default();
    let (_dir, path, mut ui) = open(&host, false);
    press(&mut ui, "meeting-record");
    assert_eq!(ui.take_focus(), Some("meeting-recording-cancel"));
    assert!(!ui.input("meeting-recording-start", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("meeting-record"));
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "meeting-record");
    press(&mut ui, "meeting-recording-settings");
    press(&mut ui, "meetings-setup-audio");
    assert!(host.0.lock().unwrap().calls.is_empty());
    press(&mut ui, "meetings-audio-microphone");
    step(&mut ui);
    save(&mut ui);
    press(&mut ui, "settings-close");
    assert_eq!(
        read(&path)["meeting_prefs"]["auto_record"]["enabled"],
        false
    );
    host.0.lock().unwrap().denied = true;
    start(&mut ui);
    assert!(ui.node("meeting-recording-alert").is_some());
    assert_eq!(
        host.0.lock().unwrap().calls,
        ["permission", "status", "preflight"]
    );
}

#[test]
fn meeting_recording_stop_survives_navigation_and_retries_only_the_unsaved_phase() {
    let host = Host::default();
    host.0.lock().unwrap().fail_stop = true;
    host.0.lock().unwrap().fail_save = true;
    let (_dir, path, mut ui) = open(&host, true);
    start(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-recording-stop"));
    assert_eq!(
        ui.node("meeting-recording-stop").unwrap().control.name(),
        "Stop recording"
    );
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(0)));
    press(&mut ui, "meeting-recording-stop");
    step(&mut ui);
    assert!(ui.node("meeting-recording-alert").is_some());
    press(&mut ui, "meeting-recording-stop");
    step(&mut ui);
    assert!(ui.node("meeting-recording-stop").is_none());
    press(&mut ui, "meeting-recording-save");
    step(&mut ui);
    assert!(ui.node("meeting-recording-stop").is_none());
    assert!(ui.node("draft").is_some());
    let state = host.0.lock().unwrap();
    assert_eq!(
        state.calls,
        [
            "status",
            "preflight",
            "create",
            "start",
            "stop",
            "status",
            "stop",
            "finish",
            "finish"
        ]
    );
    assert_eq!(state.ended, [EpochMs::new(150).unwrap(); 2]);
    drop(state);
    let saved = read(&path);
    let cache = &saved["meeting_cache"];
    assert_eq!(cache["future"], "kept");
    assert_eq!(cache["records"]["garden"]["title"], "Garden planning");
    assert!(cache["records"]["garden"]["audio_path"].is_null());
}

#[test]
fn meeting_recording_lost_start_recovers_and_close_stops_only_owned_session() {
    let host = Host::default();
    host.0.lock().unwrap().lose_start = true;
    let (_dir, path, mut ui) = open(&host, true);
    start(&mut ui);
    assert!(ui.node("meeting-recording-stop").is_some());
    drop(ui);
    assert_eq!(
        host.0.lock().unwrap().calls,
        [
            "status",
            "preflight",
            "create",
            "start",
            "status",
            "stop",
            "finish"
        ]
    );
    assert_eq!(
        read(&path)["meeting_cache"]["records"]["garden"]["title"],
        "Garden planning"
    );
}

#[test]
fn meeting_recording_does_not_stop_or_finalize_another_generation() {
    let host = Host::default();
    let (_dir, _, mut ui) = open(&host, true);
    start(&mut ui);
    let different = Uuid::new_v4();
    host.0.lock().unwrap().active.as_mut().unwrap().generation = different;
    press(&mut ui, "meeting-recording-stop");
    step(&mut ui);
    assert!(ui.node("meeting-recording-alert").is_some());
    assert!(ui.node("meeting-recording-stop").is_none());
    press(&mut ui, "meeting-recording-check");
    step(&mut ui);
    assert!(ui.node("meeting-recording-stop").is_some());
    drop(ui);
    let state = host.0.lock().unwrap();
    assert_eq!(state.active.as_ref().unwrap().generation, different);
    assert_eq!(
        state.calls,
        [
            "status",
            "preflight",
            "create",
            "start",
            "stop",
            "status",
            "status"
        ]
    );
}

#[test]
fn meeting_recording_rejected_start_closes_the_unused_live_meeting() {
    let host = Host::default();
    host.0.lock().unwrap().reject_start = true;
    let (_dir, _, mut ui) = open(&host, true);
    start(&mut ui);
    assert!(ui.node("meeting-recording-stop").is_none());
    assert!(ui.node("meeting-recording-alert").is_some());
    assert_eq!(
        host.0.lock().unwrap().calls,
        ["status", "preflight", "create", "start", "finish"]
    );
}

#[test]
fn meeting_recording_close_before_queued_start_never_opens_audio() {
    let host = Host::default();
    let (_dir, _, mut ui) = open(&host, true);
    press(&mut ui, "meeting-record");
    press(&mut ui, "meeting-recording-start");
    let pending = ui.take_requests().pop().unwrap();
    drop(ui);
    let _ = pending.run();
    assert!(host.0.lock().unwrap().calls.is_empty());
}

#[test]
fn meeting_recording_cache_retry_keeps_a_replacement_and_never_repeats_stop() {
    let host = Host::default();
    let (_dir, path, mut ui) = open(&host, true);
    start(&mut ui);
    let original = fs::read(&path).unwrap();
    let mut replacement = read(&path);
    let mut other = Meeting::new("Different recording", 120.);
    other.id = "garden".to_owned();
    replacement["meeting_cache"]["records"]["garden"] = json!(other);
    fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
    press(&mut ui, "meeting-recording-stop");
    step(&mut ui);
    assert!(ui.node("meeting-recording-save").is_some());
    assert_eq!(read(&path), replacement);
    fs::write(&path, original).unwrap();
    press(&mut ui, "meeting-recording-save");
    step(&mut ui);
    step(&mut ui);
    assert!(ui.node("meeting-history").is_some());
    assert_eq!(
        host.0.lock().unwrap().calls,
        ["status", "preflight", "create", "start", "stop", "finish"]
    );
}

#[test]
fn meeting_recording_compact_dock_expands_without_stopping_and_rejects_a_repeated_stop() {
    let host = Host::default();
    let (_dir, _path, mut ui) = open(&host, true);
    assert!(ui.node("meeting-recording-collapse").is_none());
    start(&mut ui);
    assert!(
        ui.node("meeting-recording-collapse").is_some(),
        "The live meeting cannot move to a compact dock"
    );
    press(&mut ui, "meeting-recording-collapse");
    assert!(ui.node("meeting-recording-expand").is_some());
    press(&mut ui, "meeting-recording-expand");
    assert!(ui.node("meeting-recording-stop").is_some());
    assert_eq!(ui.take_focus(), Some("meeting-recording-collapse"));
    press(&mut ui, "meeting-recording-collapse");
    press(&mut ui, "meeting-recording-stop");
    assert!(!ui.input("meeting-recording-stop", Input::Activate));
    step(&mut ui);
    assert!(ui.node("meeting-recording-expand").is_none());
    assert!(ui.node("meeting-recording-collapse").is_none());
}

#[test]
fn agenda_editor_meeting_requires_review_and_a_matching_saved_event() {
    fn saved_event(host: &Host) -> (bruhs_os::temp::TempDir, PathBuf, Session<Sidebar>) {
        use bruhs_ui::calendar as cal;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = fixture(dir.path());
        let mut state = read(&path);
        let date = cal::now().date();
        state["meeting_prefs"]["audio_mode"] = json!("microphone_only");
        state["calendar_events"] = json!([{
            "id":"site-visit","title":"Review the crop","start_at":format!("{date}T10:00:00"),
            "end_at":format!("{date}T11:00:00"),"all_day":false
        }]);
        fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
        let access = host.clone();
        let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |model| {
            model.dock.library.source = Some(path.clone());
            model.dock.library.writable = true;
            model.dock.install_recording(
                Some(Arc::new(move |request| {
                    assert!(request.is_none());
                    access.0.lock().unwrap().calls.push("preflight");
                    Ok(MeetingAudioAccess {
                        microphone: true,
                        system_audio: false,
                    })
                })),
                Some(Arc::new(host.clone())),
            );
        })
        .unwrap();
        press(&mut ui, "apps");
        assert!(ui.input("apps-list", Input::Open(2)));
        press(&mut ui, "calendar-day");
        press(&mut ui, "calendar-grid-events");
        press(&mut ui, "agenda-list");
        (dir, path, ui)
    }

    let host = Host::default();
    let (_root, path, mut ui) = saved_event(&host);
    ui.node("event-record-meeting")
        .expect("Missing Record meeting on the saved local event");
    assert!(ui.input("agenda-title", Input::Edit("Unsaved".into())));
    assert!(!ui.input("event-record-meeting", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Review the crop".into())));
    press(&mut ui, "event-record-meeting");
    assert_eq!(ui.take_focus(), Some("meeting-recording-cancel"));
    assert_eq!(
        ui.node("meeting-recording-title").unwrap().control.name(),
        "Review the crop"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("event-record-meeting"));
    assert!(host.0.lock().unwrap().calls.is_empty());
    press(&mut ui, "event-record-meeting");
    assert!(host.0.lock().unwrap().calls.is_empty());
    let mut state = read(&path);
    state["calendar_events"][0]["title"] = json!("New event with the same id");
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    press(&mut ui, "meeting-recording-start");
    step(&mut ui);
    assert!(host.0.lock().unwrap().calls.is_empty());
    assert!(ui.node("meeting-recording-alert").is_some());
    assert!(ui.node("meeting-recording-stop").is_none());
}
