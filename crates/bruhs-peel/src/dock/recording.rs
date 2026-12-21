use super::settings::meetings::Audio;
use super::*;
use bruhs_models::{
    api::{CaptureSession, MeetingAudioMode as Mode},
    MeetingPrefs, TranscriptionProvider,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
mod engine;
mod storage;
mod view;
use engine::{Engine, Phase, ResultState, Task};
pub use engine::{MeetingRecorder, RecordingError};

const RECORD: Key = "meeting-record";
const RECORDING: Key = "meeting-recording-work";
const SETTINGS: Key = "meeting-recording-settings";
const CHECK: Key = "meeting-recording-check";
const START: Key = "meeting-recording-start";
const COLLAPSE: Key = "meeting-recording-collapse";
const EXPAND: Key = "meeting-recording-expand";
const STOP: Key = "meeting-recording-stop";
const SAVE: Key = "meeting-recording-save";
const CANCEL: Key = "meeting-recording-cancel";

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_meeting_recorder(mut self, host: impl MeetingRecorder + 'static) -> Self {
        self.meeting_recorder = Some(Arc::new(host));
        self
    }
}

#[derive(Default)]
pub(crate) struct Recorder {
    engine: Option<Arc<Mutex<Engine>>>,
    alive: Arc<()>,
    path: Option<PathBuf>,
    compact: bool,
    state: ResultState,
    busy: Option<&'static str>,
    review: Option<Review>,
}
impl Dock {
    pub(crate) fn install_recording(
        &mut self,
        audio: Option<Audio>,
        host: Option<Arc<dyn MeetingRecorder>>,
    ) {
        self.meetings.audio = audio;
        self.recording.engine = host.map(|host| Arc::new(Mutex::new(Engine { host, owned: None })));
        self.recording.path = self
            .library
            .source
            .clone()
            .filter(|_| self.library.writable);
    }
}
impl Recorder {
    pub(super) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.alive = Arc::new(());
        if let Some(engine) = self.engine.take() {
            if let Ok(mut worker) = engine.lock() {
                worker.close(self.path.as_deref());
            }
        }
    }
}

struct Review {
    prefs: Arc<MeetingPrefs>,
    title: String,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Review,
    Title(String),
    Configure,
    Cancel,
    Start,
    Check,
    Stop(CaptureSession),
    Compact(CaptureSession, bool),
    Save,
    Done(ResultState),
}

fn event(edit: Edit) -> Action {
    action(Event::Recording(edit))
}

impl Sidebar {
    fn recording_enabled(&self) -> bool {
        cfg!(target_os = "macos")
            && self.dock.recording.engine.is_some()
            && self.dock.meetings.loaded
            && self.dock.meetings.audio.is_some()
            && self.live.as_ref().is_some_and(|l| !l.read_only_store())
    }

    pub(super) fn recording_event(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let enabled = self.recording_enabled();
        let visible = self.dock.page == Page::Meetings;
        let modal = self.dock.open();
        let recorder = &mut self.dock.recording;
        if let Edit::Done(state) = edit {
            if recorder.busy.take().is_none() {
                return;
            }
            let saved = state.saved;
            recorder.compact = false;
            recorder.state = state;
            if !modal && visible {
                if saved {
                    self.refresh_recording_history(cx);
                } else {
                    cx.focus(recorder.primary());
                }
            }
            return;
        }
        if let Edit::Compact(expected, compact) = edit {
            if !modal
                && (!compact || recorder.busy.is_none())
                && matches!(&recorder.state.phase,Phase::Live(session) if *session==expected)
            {
                recorder.compact = compact;
                if !compact {
                    cx.focus(COLLAPSE);
                }
            }
            return;
        }
        if recorder.busy.is_some() || recorder.engine.is_none() {
            return;
        }
        let idle = matches!(recorder.state.phase, Phase::Idle);
        let (task, progress) = match edit {
            Edit::Review if enabled && visible && idle && !modal => {
                let Some(prefs) = self.dock.meetings.prefs.clone() else {
                    return;
                };
                recorder.review = Some(Review {
                    prefs,
                    title: format!(
                        "Meeting at {}",
                        bruhs_ui::calendar::now().format(bruhs_ui::clock_format::pattern())
                    ),
                });
                cx.focus(CANCEL);
                return;
            }
            Edit::Title(s) => {
                if let Some(review) = &mut recorder.review {
                    review.title = s;
                }
                return;
            }
            Edit::Cancel if recorder.review.is_some() => {
                recorder.review = None;
                cx.focus(RECORD);
                return;
            }
            Edit::Configure if visible && recorder.review.is_some() => {
                recorder.review = None;
                self.show_appearance(RECORD, cx);
                self.edit_settings(settings::Edit::Section(settings::MEETINGS), cx);
                return;
            }
            Edit::Start if enabled && visible && idle => {
                let Some(review) = recorder.review.as_ref() else {
                    return;
                };
                if !review.valid() || self.dock.meetings.prefs.as_ref() != Some(&review.prefs) {
                    return;
                }
                let Some(audio) = self.dock.meetings.audio.clone() else {
                    return;
                };
                let task = Task::Start(
                    review.title.trim().to_owned(),
                    review.prefs.clone(),
                    audio,
                    Arc::downgrade(&recorder.alive),
                );
                recorder.review = None;
                (task, "Starting recording…")
            }
            Edit::Check
                if !modal
                    && (enabled && visible && idle
                        || matches!(recorder.state.phase, Phase::Unknown(_))) =>
            {
                (Task::Recover, "Checking recording…")
            }
            Edit::Stop(expected)
                if !modal
                    && matches!(&recorder.state.phase, Phase::Live(current) if *current==expected) =>
            {
                (Task::Stop, "Stopping recording…")
            }
            Edit::Save
                if !modal
                    && matches!(recorder.state.phase, Phase::Finish(..) | Phase::Cache(_)) =>
            {
                (Task::Save, "Saving meeting…")
            }
            _ => return,
        };
        let worker = Arc::downgrade(recorder.engine.as_ref().expect("recorder"));
        let phase = recorder.state.phase.clone();
        let path = recorder.path.clone();
        if cx.submit(RECORDING, move || {
            let state = worker
                .upgrade()
                .map(|worker| {
                    worker
                        .lock()
                        .expect("meeting operation")
                        .run(task, &phase, path.as_deref())
                })
                .unwrap_or_default();
            event(Edit::Done(state))
        }) {
            recorder.busy = Some(progress);
            recorder.state.message = None;
        }
    }
}

impl Review {
    fn valid(&self) -> bool {
        let title = self.title.trim();
        !title.is_empty()
            && title.chars().count() <= 200
            && !title.chars().any(char::is_control)
            && self.prefs.audio_mode.is_some()
            && self.prefs.transcription.validate().is_ok()
    }
}
