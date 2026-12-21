use super::*;
use bruhs_models::{EpochMs, Meeting, MeetingStatus};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub enum RecordingError {
    Unavailable,
    Rejected,
    Uncertain,
}

pub trait MeetingRecorder: Send + Sync {
    fn active(&self) -> Result<Option<CaptureSession>, RecordingError>;
    fn create(&self, title: &str) -> Result<Meeting, RecordingError>;
    fn start(
        &self,
        meeting: &Meeting,
        prefs: &MeetingPrefs,
    ) -> Result<CaptureSession, RecordingError>;
    fn stop(&self, session: &CaptureSession) -> Result<EpochMs, RecordingError>;
    fn finish(&self, id: &str, ended: EpochMs) -> Result<Meeting, RecordingError>;
}

#[derive(Clone, Default)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Live(CaptureSession),
    Unknown(String),
    Finish(String, EpochMs),
    Cache(Arc<Meeting>),
}
#[derive(Clone, Default)]
pub(crate) struct ResultState {
    pub phase: Phase,
    pub started: Option<std::time::Instant>,
    pub message: Option<&'static str>,
    pub saved: bool,
}
impl Phase {
    fn message(self, message: &'static str) -> ResultState {
        ResultState {
            phase: self,
            started: None,
            message: Some(message),
            saved: false,
        }
    }
}
pub(super) enum Task {
    Start(String, Arc<MeetingPrefs>, Audio, std::sync::Weak<()>),
    Recover,
    Stop,
    Save,
}

pub(super) struct Engine {
    pub host: Arc<dyn MeetingRecorder>,
    pub owned: Option<CaptureSession>,
}

const UNAVAILABLE: &str =
    "Can’t reach the recorder. Check that the local capture service is up to date and running.";
const UNCERTAIN: &str = "Recording status unknown. Check the local capture service and try again.";
const REPLACED: &str = "The active recording changed. The new recording was left alone.";
const FAILED: &str = "Recording didn’t start. Check the audio device and try again.";
const UNSAVED: &str = "Audio stopped. Retry saving the meeting.";

impl Engine {
    pub(super) fn run(&mut self, task: Task, phase: &Phase, path: Option<&Path>) -> ResultState {
        match (task, phase) {
            (Task::Start(title, prefs, audio, alive), Phase::Idle) => {
                if alive.strong_count() == 0 {
                    return ResultState::default();
                }
                let Some(mode) = prefs.audio_mode else {
                    return Phase::Idle.message("Set up meeting audio before recording.");
                };
                if prefs.transcription.validate().is_err() {
                    return Phase::Idle
                        .message("Check the transcription model in Meetings settings.");
                }
                match self.host.active() {
                    Ok(None) => {}
                    Ok(Some(_)) => {
                        return Phase::Idle
                            .message("A meeting is already recording. Check the active recording.")
                    }
                    Err(_) => return Phase::Idle.message(UNAVAILABLE),
                }
                match audio(None) {
                    Ok(grants) if grants.allows(mode) => {}
                    Ok(_) => {
                        return Phase::Idle
                            .message("Audio access denied. Set up meeting audio and try again.")
                    }
                    Err(_) => return Phase::Idle.message(UNAVAILABLE),
                }
                if alive.strong_count() == 0 {
                    return ResultState::default();
                }
                let Ok(meeting) = self.host.create(&title) else {
                    return Phase::Idle
                        .message("Couldn’t create the meeting. Check the local server.");
                };
                if !valid(&meeting)
                    || meeting.status != MeetingStatus::Live
                    || meeting.ended_at_ms.is_some()
                {
                    return Phase::Idle.message(
                        "The server returned an invalid meeting. Recording didn’t start.",
                    );
                }
                if alive.strong_count() == 0 {
                    return self.abandon(meeting.id);
                }
                match self.host.start(&meeting, &prefs) {
                    Ok(session) if session.meeting_id == meeting.id => {
                        let mut live = self.live(session);
                        let age = (EpochMs::now().as_f64() - meeting.started_at_ms).max(0.);
                        live.started = std::time::Duration::try_from_secs_f64(age / 1000.)
                            .ok()
                            .and_then(|age| std::time::Instant::now().checked_sub(age));
                        live
                    }
                    Err(RecordingError::Rejected) => self.abandon(meeting.id),
                    _ => self.reconcile(&meeting.id),
                }
            }
            (Task::Recover, Phase::Unknown(id)) => self.reconcile(id),
            (Task::Recover, Phase::Idle) => match self.host.active() {
                Ok(Some(active)) if bruhs_models::ids::validate_id(&active.meeting_id).is_ok() => {
                    Phase::Live(active).message("Found an active recording on this Mac.")
                }
                Ok(None) => Phase::Idle.message("No recording is active."),
                _ => Phase::Idle.message(UNAVAILABLE),
            },
            (Task::Stop, Phase::Live(session)) => match self.host.stop(session) {
                Ok(ended) => {
                    self.owned = None;
                    self.finish(&session.meeting_id, ended, path)
                }
                Err(_) => match self.host.active() {
                    Ok(Some(current)) if current != *session => {
                        self.owned = None;
                        Phase::Idle.message(REPLACED)
                    }
                    Ok(None) => {
                        self.owned = None;
                        Phase::Idle.message("Recording stopped without confirmation. Check the meeting before recording again.")
                    }
                    Ok(Some(_)) => phase
                        .clone()
                        .message("Couldn’t stop recording. Retry Stop."),
                    Err(_) => phase
                        .clone()
                        .message("Recording may still be active. Retry Stop."),
                },
            },
            (Task::Save, Phase::Finish(id, ended)) => self.finish(id, *ended, path),
            (Task::Save, Phase::Cache(meeting)) => cache(meeting.clone(), path),
            _ => phase
                .clone()
                .message("Check the current recording before trying again."),
        }
    }

    fn live(&mut self, session: CaptureSession) -> ResultState {
        self.owned = Some(session.clone());
        ResultState {
            phase: Phase::Live(session),
            ..Default::default()
        }
    }

    fn abandon(&self, id: String) -> ResultState {
        let ended = EpochMs::now();
        match self.host.finish(&id, ended) {
            Ok(meeting) if meeting.id == id && meeting.status != MeetingStatus::Live => {
                Phase::Idle.message(FAILED)
            }
            _ => Phase::Finish(id, ended)
                .message("Recording didn’t start. Retry closing the meeting."),
        }
    }

    fn reconcile(&mut self, id: &str) -> ResultState {
        match self.host.active() {
            Ok(Some(session)) if session.meeting_id == id => self.live(session),
            Ok(_) => self.abandon(id.to_owned()),
            Err(_) => Phase::Unknown(id.to_owned()).message(UNCERTAIN),
        }
    }

    fn finish(&self, id: &str, ended: EpochMs, path: Option<&Path>) -> ResultState {
        match self.host.finish(id, ended) {
            Ok(meeting)
                if meeting.id == id
                    && valid(&meeting)
                    && meeting.status == MeetingStatus::Ended
                    && meeting.ended_at_ms.is_some() =>
            {
                cache(Arc::new(meeting), path)
            }
            _ => Phase::Finish(id.to_owned(), ended).message(UNSAVED),
        }
    }

    pub(super) fn close(&mut self, path: Option<&Path>) {
        if let Some(session) = self.owned.take() {
            let stopped = self.run(Task::Stop, &Phase::Live(session), path);
            if !stopped.saved {
                eprintln!("Meeting recording couldn’t be confirmed on close. Check the recorder in Meetings.");
            }
        }
    }
}

fn valid(meeting: &Meeting) -> bool {
    bruhs_models::ids::validate_id(&meeting.id).is_ok()
        && EpochMs::from_f64_floor(meeting.started_at_ms).is_ok()
        && meeting
            .ended_at_ms
            .is_none_or(|end| end.is_finite() && end >= meeting.started_at_ms)
}

fn cache(meeting: Arc<Meeting>, path: Option<&Path>) -> ResultState {
    if let Some(path) = path {
        if super::storage::save(path, &meeting).is_err() {
            return Phase::Cache(meeting)
                .message("Meeting saved on the server. Retry updating local history.");
        }
    }
    ResultState {
        saved: true,
        ..Default::default()
    }
}
