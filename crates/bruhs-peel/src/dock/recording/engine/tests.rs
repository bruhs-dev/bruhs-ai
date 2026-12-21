use super::*;
use bruhs_models::{api::MeetingAudioAccess, Uuid};
use bruhs_ui::calendar::PersistedCalendarEvent;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Host {
    wrong_link: bool,
    creates: AtomicUsize,
    starts: AtomicUsize,
    finishes: AtomicUsize,
}

impl MeetingRecorder for Host {
    fn active(&self) -> Result<Option<CaptureSession>, RecordingError> {
        Ok(None)
    }
    fn create(&self, _: &str) -> Result<Meeting, RecordingError> {
        panic!("an event may never fall back to manual creation")
    }
    fn create_for_event(&self, title: &str, id: &str) -> Result<Meeting, RecordingError> {
        self.creates.fetch_add(1, Ordering::SeqCst);
        assert_eq!(title, "Review");
        assert_eq!(id, "saved-event");
        let mut meeting = Meeting::new(title, 100.);
        meeting.calendar_event_id = Some(if self.wrong_link { "another" } else { id }.to_owned());
        Ok(meeting)
    }
    fn start(&self, meeting: &Meeting, _: &MeetingPrefs) -> Result<CaptureSession, RecordingError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        Ok(CaptureSession {
            meeting_id: meeting.id.clone(),
            generation: Uuid::new_v4(),
        })
    }
    fn stop(&self, _: &CaptureSession) -> Result<EpochMs, RecordingError> {
        Ok(EpochMs::new(110).unwrap())
    }
    fn finish(&self, id: &str, ended: EpochMs) -> Result<Meeting, RecordingError> {
        let mut meeting = Meeting::new("Review", 100.);
        meeting.id = id.to_owned();
        meeting.status = MeetingStatus::Ended;
        meeting.ended_at_ms = Some(ended.as_f64());
        let first = self.finishes.fetch_add(1, Ordering::SeqCst) == 0;
        meeting.calendar_event_id = Some(if first { "changed" } else { "saved-event" }.to_owned());
        Ok(meeting)
    }
}

#[test]
fn meeting_recording_event_checks_settings_identity_and_server_response_before_capture() {
    for case in [
        "settings",
        "duplicate",
        "during-preflight",
        "wrong-link",
        "ok",
    ] {
        let event = Arc::new(PersistedCalendarEvent {
            id: "saved-event".into(),
            title: "Review".into(),
            start_at: "2026-05-12T09:00:00".into(),
            end_at: "2026-05-12T10:00:00".into(),
            ..Default::default()
        });
        let prefs = Arc::new(MeetingPrefs {
            audio_mode: Some(Mode::MicrophoneOnly),
            ..Default::default()
        });
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("desktop.json");
        let mut state = serde_json::json!({"calendar_events":[&*event],"meeting_prefs":&*prefs});
        match case {
            "settings" => state["meeting_prefs"]["audio_mode"] = serde_json::json!(null),
            "duplicate" => state["calendar_events"] = serde_json::json!([&*event, &*event]),
            _ => {}
        }
        std::fs::write(&path, state.to_string()).unwrap();
        let external = path.clone();
        let audio: Audio = Arc::new(move |request| {
            assert!(request.is_none());
            if case == "during-preflight" {
                std::fs::write(&external, r#"{"calendar_events":[]}"#).unwrap();
            }
            Ok(MeetingAudioAccess {
                microphone: true,
                system_audio: false,
            })
        });
        let host = Arc::new(Host {
            wrong_link: case == "wrong-link",
            creates: AtomicUsize::new(0),
            starts: AtomicUsize::new(0),
            finishes: AtomicUsize::new(0),
        });
        let alive = Arc::new(());
        let mut engine = Engine {
            host: host.clone(),
            owned: None,
            calendar_event: None,
        };
        let task = Task::Start(
            Some(event),
            "Review".to_owned(),
            prefs,
            audio,
            Arc::downgrade(&alive),
        );
        let result = engine.run(task, &Phase::Idle, Some(&path));
        assert_eq!(
            host.creates.load(Ordering::SeqCst),
            usize::from(matches!(case, "ok" | "wrong-link")),
            "{case}"
        );
        assert_eq!(
            host.starts.load(Ordering::SeqCst),
            usize::from(case == "ok"),
            "{case}"
        );
        assert_eq!(host.finishes.load(Ordering::SeqCst), 0);
        assert_eq!(
            matches!(result.phase, Phase::Live(_)),
            case == "ok",
            "{case}"
        );
        if case == "ok" {
            let stopped = engine.run(Task::Stop, &result.phase, Some(&path));
            assert!(matches!(stopped.phase, Phase::Finish(..)));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), state.to_string());
            assert!(engine.run(Task::Save, &stopped.phase, Some(&path)).saved);
            assert_eq!(host.starts.load(Ordering::SeqCst), 1);
        }
    }
}
