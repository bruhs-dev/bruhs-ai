use super::*;
use bruhs_models::{
    api::{CaptureSession, MeetingAudioAccess, MeetingAudioMode},
    EpochMs, Meeting, MeetingPrefs, MeetingStatus, Uuid,
};
use bruhs_peel::{
    panel::{Backend, Page, Read, Snapshot},
    MeetingRecorder, RecordingError,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSTableView, NSWindow};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub(super) struct Host(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    links: usize,
    active: Option<CaptureSession>,
    record: Option<Meeting>,
    preflight: usize,
    starts: usize,
    stops: usize,
    finishes: usize,
}
impl Backend for Host {
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        Err("fixture".to_owned())
    }
    fn tasks(
        &self,
        _: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn open_preview(&self, url: &str) -> Result<(), String> {
        assert_eq!(url, "https://calendar.example.test/meeting");
        self.0.lock().expect("link log").links += 1;
        Ok(())
    }
}

impl MeetingRecorder for Host {
    fn active(&self) -> Result<Option<CaptureSession>, RecordingError> {
        Ok(self.0.lock().expect("recorder").active.clone())
    }
    fn create(&self, _: &str) -> Result<Meeting, RecordingError> {
        unreachable!()
    }
    fn create_for_event(&self, title: &str, event_id: &str) -> Result<Meeting, RecordingError> {
        assert_eq!(event_id, "focus");
        assert_eq!(title, "Focus: Order seedlings");
        let mut meeting = Meeting::new(title, 100.);
        meeting.id = "from-calendar".into();
        meeting.calendar_event_id = Some(event_id.into());
        self.0.lock().expect("recorder").record = Some(meeting.clone());
        Ok(meeting)
    }
    fn start(
        &self,
        meeting: &Meeting,
        prefs: &MeetingPrefs,
    ) -> Result<CaptureSession, RecordingError> {
        assert!(!prefs.auto_record.enabled);
        assert_eq!(prefs.audio_mode, Some(MeetingAudioMode::MicrophoneOnly));
        let session = CaptureSession {
            meeting_id: meeting.id.clone(),
            generation: Uuid::new_v4(),
        };
        let mut state = self.0.lock().expect("recorder");
        state.active = Some(session.clone());
        state.starts += 1;
        drop(state);
        Ok(session)
    }
    fn stop(&self, session: &CaptureSession) -> Result<EpochMs, RecordingError> {
        let mut state = self.0.lock().expect("recorder");
        assert_eq!(state.active.take().as_ref(), Some(session));
        state.stops += 1;
        drop(state);
        Ok(EpochMs::new(151).expect("synthetic stop time"))
    }
    fn finish(&self, id: &str, ended: EpochMs) -> Result<Meeting, RecordingError> {
        let mut state = self.0.lock().expect("recorder");
        let mut meeting = state.record.clone().expect("created from event");
        state.finishes += 1;
        drop(state);
        assert_eq!(meeting.id, id);
        meeting.ended_at_ms = Some(ended.as_f64());
        meeting.status = MeetingStatus::Ended;
        Ok(meeting)
    }
}
impl Host {
    pub(super) fn install(&self, services: DesktopServices) -> DesktopServices {
        let host = self.clone();
        services
            .with_panel(self.clone())
            .with_meeting_recorder(self.clone())
            .with_meeting_audio(move |request| {
                assert!(request.is_none());
                host.0.lock().expect("preflight").preflight += 1;
                Ok(MeetingAudioAccess {
                    microphone: true,
                    system_audio: false,
                })
            })
    }
    pub(super) fn editor(&self, w: &NSWindow, dir: &Path) {
        let snap = |name| capture(w, dir, name);
        let esc = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
        let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
        press(w, "calendar-month");
        press(w, "calendar-record-16-0");
        press(w, "calendar-card-edit");
        control(w, "event-record-meeting");
        snap("event-local");
        check_picker(w, dir);
        press(w, "event-color-select");
        let list = control(w, "event-color-options")
            .downcast::<NSTableView>()
            .expect("event colors");
        assert_eq!(list.numberOfRows(), 7);
        assert_eq!(list.selectedRow(), 0);
        snap("event-color");
        send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
        enter(w);
        assert!(focused("event-color-select"));
        let color = control(w, "event-color-select")
            .downcast::<NSButton>()
            .expect("selected event color");
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*color)
                .expect("color label")
                .to_string(),
            "Event color, Blueberry"
        );
        assert!(!control(w, "event-record-meeting")
            .downcast::<NSButton>()
            .expect("save first")
            .isEnabled());
        esc();
        assert!(focused("calendar-record-16-0"));
        press(w, "calendar-record-16-1");
        press(w, "calendar-card-details");
        assert!(find_control(w, "event-record-meeting").is_none());
        assert!(find_control(w, "agenda-delete").is_none());
        assert!(find_control(w, "agenda-save").is_none());
        control(w, "event-provider-link");
        snap("event-invite");
        assert_eq!(self.0.lock().expect("link log").links, 0);
        press(w, "event-provider-link");
        press(w, "agenda-cancel");
        press(w, "agenda-new");
        snap("event-create");
        esc();
        press(w, "calendar-record-16-2");
        press(w, "calendar-card-edit");
        control(w, "event-open-task");
        snap("event-focus");
        w.setContentSize(NSSize::new(390., 340.));
        for key in [
            "agenda-cancel",
            "agenda-save",
            "agenda-delete",
            "event-open-task",
            "event-record-meeting",
        ] {
            let action = control(w, key);
            let rect = action.convertRect_toView(action.bounds(), None);
            assert!(
                rect.size.height >= 28.
                    && rect.origin.y >= 0.
                    && rect.origin.x >= 0.
                    && rect.origin.x + rect.size.width <= 390.,
                "{key} clipped"
            );
        }
        snap("event-compact");
        w.setContentSize(NSSize::new(1280., 900.));
        press(w, "event-record-meeting");
        assert!(focused("meeting-recording-cancel"));
        snap("event-review");
        esc();
        assert!(focused("event-record-meeting"));
        assert_eq!(self.0.lock().expect("cancelled review").preflight, 0);
        press(w, "agenda-cancel");
        press(w, "calendar-week");
    }
}

pub(super) struct Finish {
    pub(super) host: Host,
    pub(super) dir: PathBuf,
    pub(super) root: bruhs_os::temp::TempDir,
    pub(super) deadline: Instant,
}
impl Finish {
    pub(super) fn drive(self, step: usize) {
        let outcome = std::panic::catch_unwind(|| self.advance(step));
        if let Ok(Some(next)) = outcome {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(100)).expect("timer"),
                    move || self.drive(next),
                )
                .expect("event recorder step");
            return;
        }
        drop(self);
        if outcome.is_ok() {
            println!("AppKit Calendar editor, links and reviewed event recording passed");
            println!("AppKit Calendar event previews passed");
        }
        std::process::exit(i32::from(outcome.is_err()));
    }
    fn advance(&self, step: usize) -> Option<usize> {
        let w = &*test_window();
        assert!(
            Instant::now() < self.deadline,
            "Calendar recording stalled at {step}"
        );
        match step {
            0 => {
                if self.host.0.lock().expect("link log").links == 0 {
                    return Some(step);
                }
                assert!(shortcut(w, "k", 40, false));
                type_field(w, "command-query", "Calendar");
                enter(w);
                press(w, "calendar-month");
                press(w, "calendar-record-16-2");
                press(w, "calendar-card-edit");
                press(w, "event-record-meeting");
                assert_eq!(self.host.0.lock().expect("event review").preflight, 0);
                press(w, "meeting-recording-start");
            }
            1 => {
                if find_control(w, "meeting-recording-stop").is_none() {
                    return Some(step);
                }
                capture(w, &self.dir, "event-started");
                press(w, "meeting-recording-stop");
            }
            2 => {
                if find_control(w, "meeting-recording-status").is_some() {
                    return Some(step);
                }
                let file =
                    fs::read(self.root.path().join("desktop.json")).expect("temporary workspace");
                let saved: serde_json::Value =
                    serde_json::from_slice(&file).expect("saved workspace");
                let record = &saved["meeting_cache"]["records"]["from-calendar"];
                assert_eq!(record["calendar_event_id"], "focus");
                assert_eq!(record["title"], "Focus: Order seedlings");
                let state = self.host.0.lock().expect("calendar fixture calls");
                assert_eq!(
                    (
                        state.links,
                        state.preflight,
                        state.starts,
                        state.stops,
                        state.finishes
                    ),
                    (1, 1, 1, 1, 1)
                );
                drop(state);
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
}
fn check_picker(w: &NSWindow, dir: &Path) {
    let field = |key| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("date or time field")
            .stringValue()
            .to_string()
    };
    let label = |key| {
        let button = control(w, key)
            .downcast::<NSButton>()
            .expect("picker action");
        NSAccessibility::accessibilityLabel(&*button)
            .expect("picker action name")
            .to_string()
    };
    let esc = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    assert_eq!(label("event-start-picker"), "Event start, 2026-05-12 09:00");
    press(w, "event-start-picker");
    assert_eq!(label("day-12"), "2026-05-12, selected");
    assert_eq!(field("picker-hour"), "09");
    assert_eq!(field("picker-minute"), "00");
    capture(w, dir, "event-picker-start");
    press(w, "next-month");
    assert_eq!(label("day-12"), "2026-06-12");
    assert_eq!(field("event-start"), "2026-05-12T09:00");
    esc();
    assert!(focused("event-start-picker"));
    press(w, "event-end-picker");
    assert_eq!(field("picker-hour"), "10");
    capture(w, dir, "event-picker-end");
    let hour = control(w, "picker-hour")
        .downcast::<NSTextField>()
        .expect("compact hour");
    let selection = || {
        hour.currentEditor()
            .expect("hour remains active")
            .selectedRange()
    };
    let selected = selection();
    assert!(hour.visibleRect().size.height >= 26.);
    w.setContentSize(NSSize::new(390., 340.));
    assert!(
        hour.visibleRect().size.height >= 26.,
        "hour field clipped after compact resize, editor active = {}",
        hour.currentEditor().is_some()
    );
    assert_eq!(selection(), selected);
    capture(w, dir, "event-picker-compact");
    let title = control(w, "agenda-title");
    title.scrollRectToVisible(title.bounds());
    assert!(title.visibleRect().size.height >= 26.);
    assert!(hour.visibleRect().size.height < 1.);
    w.setContentSize(NSSize::new(390., 350.));
    assert!(
        hour.visibleRect().size.height < 1.,
        "user scroll was overridden"
    );
    assert!(title.visibleRect().size.height >= 26.);
    capture(w, dir, "event-picker-user-scroll");
    w.setContentSize(NSSize::new(1280., 900.));
    assert_eq!(selection(), selected);
    assert!(hour.visibleRect().size.height >= 26.);
    press(w, "day-19");
    type_field(w, "picker-minute", "17");
    assert_eq!(field("event-end"), "2026-05-19T10:17");
    enter(w);
    assert!(focused("event-end-picker"));
    assert!(find_control(w, "picker-hour").is_none());
    type_field(w, "event-end", "2026-05-12T10:00");
    assert_eq!(field("event-start"), "2026-05-12T09:00");
}
