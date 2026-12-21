use super::{
    local_inbox::type_field,
    mac::{
        control, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    api::{CaptureSession, MeetingAudioAccess as Access, MeetingAudioMode as Mode},
    EpochMs, Meeting, MeetingPrefs, MeetingStatus, Uuid,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_peel::{MeetingRecorder, RecordingError};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::sel;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControlTextEditingDelegate, NSEventModifierFlags as Mod,
    NSTextField, NSTextInputClient, NSTextView,
};
use objc2_foundation::{NSRange, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
struct Synthetic(Arc<Mutex<Capture>>);
#[derive(Default)]
struct Capture {
    active: Option<CaptureSession>,
    record: Option<Meeting>,
    starts: usize,
    stops: usize,
    saves: usize,
}

impl MeetingRecorder for Synthetic {
    fn active(&self) -> Result<Option<CaptureSession>, RecordingError> {
        Ok(self.0.lock().expect("recorder").active.clone())
    }
    fn create(&self, title: &str) -> Result<Meeting, RecordingError> {
        let mut meeting = Meeting::new(title, 1_800_000_000_000.);
        meeting.id = "garden".into();
        self.0.lock().expect("recorder").record = Some(meeting.clone());
        Ok(meeting)
    }
    fn start(
        &self,
        meeting: &Meeting,
        prefs: &MeetingPrefs,
    ) -> Result<CaptureSession, RecordingError> {
        assert_eq!(prefs.audio_mode, Some(Mode::MicrophoneOnly));
        assert_eq!(prefs.transcription.remote_model, "test-transcription");
        let mut capture = self.0.lock().expect("recorder");
        capture.starts += 1;
        let session = CaptureSession {
            meeting_id: meeting.id.clone(),
            generation: Uuid::new_v4(),
        };
        capture.active = Some(session.clone());
        drop(capture);
        Ok(session)
    }
    fn stop(&self, id: &CaptureSession) -> Result<EpochMs, RecordingError> {
        let mut capture = self.0.lock().expect("recorder");
        assert_eq!(capture.active.take().as_ref(), Some(id));
        capture.stops += 1;
        drop(capture);
        Ok(EpochMs::new(1_800_000_120_000).expect("fixture clock"))
    }
    fn finish(&self, id: &str, ended: EpochMs) -> Result<Meeting, RecordingError> {
        let mut capture = self.0.lock().expect("recorder");
        capture.saves += 1;
        if capture.saves == 1 {
            return Err(RecordingError::Unavailable);
        }
        let mut meeting = capture.record.clone().expect("created meeting");
        drop(capture);
        assert_eq!(meeting.id, id);
        meeting.status = MeetingStatus::Ended;
        meeting.ended_at_ms = Some(ended.as_f64());
        Ok(meeting)
    }
}

struct Scene {
    recorder: Synthetic,
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    calls: Arc<Mutex<Vec<Option<Mode>>>>,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let reveal = |key: &str| {
            let v = control(w, key);
            v.scrollRectToVisible(v.bounds());
        };
        let ready = [
            "draft",
            "settings-search",
            "meetings-provider",
            "meetings-models",
            "meetings-server-model",
            "meetings-auto-record",
            "meetings-audio-both",
            "meetings-access-error",
            "meetings-ask",
            "meetings-save-notes",
            "meetings-save-notes",
            "draft",
            "meeting-record",
            "meeting-recording-cancel",
            "meeting-record",
            "meeting-recording-start",
            "meeting-recording-stop",
            "meeting-recording-save",
            "meeting-history",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "Minimum attendees");
                enter(w);
            }
            2 => {
                assert!(self.calls.lock().expect("calls").is_empty());
                assert!(find_control(w, "meetings-ask").is_none());
                capture("meetings");
                press(w, "meetings-provider");
            }
            3 => {
                capture("providers");
                send_key(w, "\u{f701}", 125, Mod::Function);
                enter(w);
            }
            4 => {
                assert!(find_control(w, "meetings-model-error").is_some());
                capture("model-required");
                type_field(w, "meetings-server-model", "test-transcription");
            }
            5 => {
                assert!(find_control(w, "meetings-model-error").is_none());
                press(w, "meetings-auto-record");
            }
            6 => {
                assert!(self.calls.lock().expect("calls").is_empty());
                capture("audio");
                press(w, "meetings-audio-both");
            }
            7 => {
                capture("denied");
                press(w, "meetings-audio-microphone");
            }
            8 => {
                type_field(w, "meetings-attendees", "4");
                let field = control(w, "meetings-attendees")
                    .downcast::<NSTextField>()
                    .expect("attendees field");
                let editor = field
                    .currentEditor()
                    .expect("focused field")
                    .downcast::<NSTextView>()
                    .expect("field editor");
                let delegate = field.delegate().expect("field delegate");
                assert_eq!(editor.string().to_string(), "4");
                // SAFETY: Mark the single UTF-16 unit and pass standard selectors to the focused field's delegate on the AppKit thread.
                unsafe {
                    editor.setMarkedText_selectedRange_replacementRange(
                        &NSString::from_str("4"),
                        NSRange::new(1, 0),
                        NSRange::new(0, 1),
                    );
                    for arrow in [sel!(moveDown:), sel!(moveUp:)] {
                        assert!(NSTextInputClient::hasMarkedText(&*editor));
                        assert!(
                            !delegate.control_textView_doCommandBySelector(&field, &editor, arrow)
                        );
                    }
                    NSTextInputClient::unmarkText(&*editor);
                }
                send_key(w, "\u{f701}", 125, Mod::Function);
                type_field(w, "meetings-delay", "60");
                send_key(w, "\u{f700}", 126, Mod::Function);
                reveal("meetings-remove-exclusion");
            }
            9 => {
                capture("recording");
                press(w, "meetings-max-plus");
                reveal("meetings-save-notes-hint");
            }
            10 => {
                capture("speakers");
                press(w, "settings-close");
            }
            11 => {
                let saved: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("desktop.json")).expect("synthetic workspace"),
                )
                .expect("state");
                let p: MeetingPrefs = serde_json::from_value(saved["meeting_prefs"].clone())
                    .expect("meeting preferences");
                if p.diarize.max_speakers != 7 {
                    return Some(step);
                }
                assert_eq!(
                    *self.calls.lock().expect("calls"),
                    [Some(Mode::MicrophoneAndSystem), Some(Mode::MicrophoneOnly)]
                );
                assert_eq!(p.audio_mode, Some(Mode::MicrophoneOnly));
                assert!(p.auto_record.enabled && p.auto_record.prompt_before_starting);
                assert_eq!(p.auto_record.min_attendees, 3);
                assert_eq!(p.auto_record.stop_delay_secs, 65);
                assert_eq!(p.transcription.remote_model, "test-transcription");
                assert_eq!(p.suppressed_events, ["garden-committee"]);
                press(w, "apps");
                for _ in 0..3 {
                    send_key(w, "\u{f701}", 125, Mod::Function);
                }
                enter(w);
            }
            12 | 14 => press(w, "meeting-record"),
            13 => {
                capture("record-review");
                assert_eq!(self.recorder.0.lock().expect("recorder").starts, 0);
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            15 => {
                assert_eq!(self.recorder.0.lock().expect("recorder").starts, 0);
                type_field(w, "meeting-recording-title", "Garden planning");
                press(w, "meeting-recording-start");
            }
            16 => {
                capture("record-live");
                let stop = control(w, "meeting-recording-stop");
                let label = if let Some(button) = stop.downcast_ref::<NSButton>() {
                    assert!(w.firstResponder().as_deref() == Some(&*stop));
                    NSAccessibility::accessibilityLabel(button).unwrap_or_else(|| button.title())
                } else {
                    super::mac::drawn_button(&stop)
                        .accessibilityLabel()
                        .expect("accessible Stop")
                };
                assert_eq!(label.to_string(), "Stop recording");
                send_key(w, " ", 49, Mod::empty());
            }
            17 => {
                capture("record-retry");
                press(w, "meeting-recording-save");
            }
            18 => {
                let state = self.recorder.0.lock().expect("recorder");
                assert_eq!((state.starts, state.stops, state.saves), (1, 1, 2));
                assert!(state.active.is_none());
                drop(state);
                assert_eq!(
                    *self.calls.lock().expect("calls"),
                    [
                        Some(Mode::MicrophoneAndSystem),
                        Some(Mode::MicrophoneOnly),
                        None
                    ]
                );
                let saved: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("desktop.json")).expect("synthetic workspace"),
                )
                .expect("state");
                assert_eq!(
                    saved["meeting_cache"]["records"]["garden"]["title"],
                    "Garden planning"
                );
                capture("record-saved");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Meetings stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(110)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Meetings step");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Meetings settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    fs::write(
        &path,
        br#"{"threads":[],"meeting_prefs":{"suppressed_events":["garden-committee"]}}"#,
    )?;
    let recorder = Synthetic::default();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_meeting_recorder(recorder.clone())
        .with_meeting_audio(move |requested| {
            log.lock().expect("calls").push(requested);
            Ok(Access {
                microphone: true,
                system_audio: false,
            })
        })
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            recorder,
            root,
            dir,
            calls,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
