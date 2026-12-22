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
    compact: bool,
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
        if step >= 25 {
            return self.transcript_step(w, step);
        }
        if step >= 19 {
            return self.dock_step(w, step);
        }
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
                if self.compact {
                    press(w, "meeting-recording-collapse");
                    return Some(19);
                }
                send_key(w, " ", 49, Mod::empty());
            }
            17 => {
                if self.compact && w.isMiniaturized() {
                    return Some(step);
                }
                if self.compact {
                    assert!(dock_window().is_none());
                }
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
                if self.compact {
                    return None;
                }
                assert!(shortcut(w, "f", 3, true));
                type_field(w, "search-query", "trellis");
                return Some(25);
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn transcript_step(&self, w: &objc2_app_kit::NSWindow, step: usize) -> Option<usize> {
        let ready = [
            "search-results",
            "meeting-transcript",
            "meeting-find",
            "meeting-find",
            "meeting-summary",
            "meeting-history",
        ];
        if find_control(w, ready[step - 25]).is_none() {
            return Some(step);
        }
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let check = |wanted: &str| {
            let view = control(w, "meeting-transcript")
                .downcast::<NSTextView>()
                .expect("transcript");
            let body = view.string().to_string();
            let range = view.selectedRange();
            assert_eq!(
                String::from_utf16(
                    &body
                        .encode_utf16()
                        .skip(range.location)
                        .take(range.length)
                        .collect::<Vec<_>>()
                )
                .expect("native selection respects Unicode boundaries"),
                wanted
            );
            assert!(
                body.contains("🍊 Opening notes")
                    && body.contains("Closing notes")
                    && !body.contains("Other recording")
            );
        };
        match step {
            25 => {
                capture("transcript-result");
                enter(w);
            }
            26 => {
                check("Order a trellis");
                capture("transcript");
                type_field(w, "meeting-find", "notes");
            }
            27 => {
                check("notes");
                press(w, "meeting-find-next");
            }
            28 => {
                check("notes");
                let view = control(w, "meeting-transcript")
                    .downcast::<NSTextView>()
                    .expect("transcript");
                let body = view.string().to_string();
                let prefix = body.strip_suffix("notes").expect("last word");
                assert_eq!(view.selectedRange().location, prefix.encode_utf16().count());
                capture("transcript-next");
                press(w, "meeting-summary-tab");
            }
            29 => {
                capture("summary");
                press(w, "meeting-summary-close");
            }
            30 => {
                assert!(find_control(w, "meeting-summary").is_none());
                let table = control(w, "meeting-history")
                    .downcast::<objc2_app_kit::NSTableView>()
                    .expect("saved meeting list");
                assert_eq!(
                    table.selectedRow(),
                    2,
                    "closing a transcript lost its original row"
                );
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn dock_step(&self, w: &objc2_app_kit::NSWindow, step: usize) -> Option<usize> {
        if step == 20 || step == 22 {
            assert!(dock_window().is_none());
            if w.isMiniaturized() {
                return Some(step);
            }
            assert_eq!(self.recorder.0.lock().expect("recorder").stops, 0);
            press(w, "meeting-recording-collapse");
            return Some(step + 1);
        }
        let dock = dock_window()
            .unwrap_or_else(|| panic!("floating meeting dock disappeared at step {step}"));
        assert_eq!(dock.frame().size, objc2_foundation::NSSize::new(280., 52.));
        let stop = control(&dock, "meeting-recording-stop");
        let expand = control(&dock, "meeting-recording-expand");
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*stop)
                .expect("stop label")
                .to_string(),
            "Stop recording"
        );
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*expand)
                .expect("expand label")
                .to_string(),
            "Expand meeting dock"
        );
        assert!(expand.frame().size.height >= 44. && stop.frame().size.height >= 44.);
        match step {
            19 => {
                if !w.isMiniaturized() {
                    return Some(step);
                }
                send_key(&dock, "\t", 48, Mod::empty());
                let first = dock.firstResponder().expect("panel keyboard focus");
                send_key(&dock, "\t", 48, Mod::empty());
                assert!(
                    dock.firstResponder().as_deref() != Some(&*first),
                    "panel Tab stayed on one control"
                );
                let elapsed = control(&dock, "compact-elapsed")
                    .downcast::<NSTextField>()
                    .expect("elapsed");
                let timestamp = elapsed.stringValue().to_string();
                assert!(timestamp.contains(':'), "missing elapsed time");
                save_view(
                    &dock.contentView().expect("panel"),
                    &self.dir.join("compact.png"),
                );
                let origin = dock.frame().origin;
                send_key(&dock, "\u{f703}", 124, Mod::empty());
                assert_eq!(dock.frame().origin.x, origin.x + 10.);
                return Some(24);
            }
            24 => {
                let elapsed = control(&dock, "compact-elapsed")
                    .downcast::<NSTextField>()
                    .expect("clock");
                assert_ne!(elapsed.stringValue().to_string(), "00:00");
                send_key(&dock, "\u{1b}", 53, Mod::empty());
                return Some(20);
            }
            21 => press(&dock, "meeting-recording-expand"),
            23 => {
                if !w.isMiniaturized() {
                    return Some(step);
                }
                save_view(
                    &dock.contentView().expect("reopened panel"),
                    &self.dir.join("compact-reopened.png"),
                );
                press(&dock, "meeting-recording-stop");
                return Some(17);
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
                    DispatchTime::try_from(Duration::from_millis(if next == 24 {
                        1250
                    } else {
                        110
                    }))
                    .expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Meetings step");
            return;
        }
        let compact = self.compact;
        drop(self);
        if result.is_ok() {
            if compact {
                println!("AppKit meeting dock passed");
            } else {
                println!("AppKit Meetings settings passed");
            }
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

fn dock_window() -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    objc2_app_kit::NSApplication::sharedApplication(mtm)
        .windows()
        .to_vec()
        .into_iter()
        .find(|window| window.title().to_string() == "Meeting dock" && window.isVisible())
}

pub(super) fn run(dir: PathBuf, compact: bool) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
          "threads":[],"meeting_prefs":{"suppressed_events":["garden-committee"]},
          "meeting_cache":{"records":{
             "april":{"id":"april","title":"Planning review","started_at_ms":1,"status":"ended","created_at":1,"updated_at":1},
             "may":{"id":"may","title":"Planning review","started_at_ms":2,"status":"ended","created_at":2,"updated_at":2}},
             "transcripts":{
              "may":[{"id":"x","meeting_id":"may","start_ms":1,"end_ms":20,"text":"Other recording","confidence":0.9,"partial":false}],
              "april":[
                {"id":"a","meeting_id":"april","start_ms":1000,"end_ms":2000,"text":"🍊 Opening notes","confidence":0.9,"partial":false},
                {"id":"b","meeting_id":"april","start_ms":65000,"end_ms":68000,"text":"Order a trellis","confidence":1.0,"partial":false},
                {"id":"c","meeting_id":"april","start_ms":130000,"end_ms":140000,"text":"Closing notes","confidence":1.0,"partial":false}
              ]}
          }
        }))?,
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
            compact,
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
