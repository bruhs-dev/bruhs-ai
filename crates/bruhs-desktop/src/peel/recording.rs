use super::server_client::{capture_start_body, ServerClient, ServerError};
use bruhs_models::{
    api::{CaptureSession, CreateMeetingBody},
    EpochMs, Meeting, MeetingPrefs,
};
use bruhs_peel::{MeetingRecorder, RecordingError as Error};
use tokio::runtime::Handle;

pub(super) struct Host {
    runtime: Handle,
    client: ServerClient,
}
impl Host {
    pub(super) fn install(
        services: bruhs_peel::chat::DesktopServices,
        runtime: Handle,
    ) -> bruhs_peel::chat::DesktopServices {
        let Ok(client) = ServerClient::workbench_client().local_recorder() else {
            return services;
        };
        let audio = client.clone();
        let permissions = runtime.clone();
        services.with_meeting_audio(move |request| {
            permissions.block_on(audio.meeting_audio_access(request))
            .map_err(|_| "Couldn’t check audio permissions. Check the local capture service and try again.".into())
        }).with_meeting_recorder(Self{runtime,client})
    }
    fn run<T>(
        &self,
        work: impl std::future::Future<Output = Result<T, ServerError>>,
    ) -> Result<T, Error> {
        self.runtime.block_on(work).map_err(|error| match error {
            ServerError::Status { code, .. } if code.is_client_error() => Error::Rejected,
            ServerError::Client(_) => Error::Unavailable,
            _ => Error::Uncertain,
        })
    }
}

impl MeetingRecorder for Host {
    fn active(&self) -> Result<Option<CaptureSession>, Error> {
        self.run(self.client.active_session())
    }
    fn create(&self, title: &str) -> Result<Meeting, Error> {
        self.run(self.client.create_meeting(CreateMeetingBody {
            title: title.into(),
            started_at_ms: EpochMs::now(),
            calendar_event_id: None,
        }))
    }
    fn create_for_event(&self, title: &str, event_id: &str) -> Result<Meeting, Error> {
        bruhs_models::ids::validate_id(event_id).map_err(|_| Error::Rejected)?;
        self.run(self.client.create_meeting(CreateMeetingBody {
            title: title.into(),
            started_at_ms: EpochMs::now(),
            calendar_event_id: Some(event_id.to_owned()),
        }))
    }
    fn start(&self, meeting: &Meeting, prefs: &MeetingPrefs) -> Result<CaptureSession, Error> {
        let body = capture_start_body(prefs, &meeting.id, meeting.started_at_ms)
            .map_err(|_| Error::Rejected)?;
        if body.audio_mode.is_none() {
            return Err(Error::Rejected);
        }
        self.run(self.client.start_session(body))
    }
    fn stop(&self, session: &CaptureSession) -> Result<EpochMs, Error> {
        self.run(self.client.stop_session(session))
    }
    fn finish(&self, id: &str, ended: EpochMs) -> Result<Meeting, Error> {
        bruhs_models::ids::validate_id(id).map_err(|_| Error::Rejected)?;
        self.run(self.client.stop_meeting(id, ended.as_f64()))
    }
}

#[cfg(test)]
#[path = "recording/tests.rs"]
mod tests;
