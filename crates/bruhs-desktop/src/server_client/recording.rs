use super::*;
use bruhs_models::{api::CaptureSession, ids::MeetingId, MeetingPrefs};

/// The daemon request recording `meeting_id` with the user's settings.
///
/// # Errors
///
/// [`ServerError::Invalid`] when the server's meeting has an id or start
/// time the daemon would refuse.
pub fn capture_start_body(
    prefs: &MeetingPrefs,
    meeting_id: &str,
    started_at_ms: f64,
) -> Result<CaptureStartBody, ServerError> {
    let d = prefs.diarize;
    Ok(CaptureStartBody {
        audio_mode: prefs.audio_mode.filter(|_| cfg!(target_os = "macos")),
        transcription: Some(prefs.transcription.clone()),
        meeting_id: MeetingId::try_from(meeting_id)
            .map_err(|_| ServerError::Invalid("The meeting has an invalid id."))?,
        started_at_ms: EpochMs::from_f64_floor(started_at_ms)
            .map_err(|_| ServerError::Invalid("The meeting has an invalid start time."))?,
        model: Some(prefs.whisper_model),
        live_model: Some(prefs.live_whisper_model),
        subspeaker_enabled: Some(d.subspeaker_enabled),
        cross_meeting_linking_auto: Some(d.cross_meeting_linking_auto),
        cross_meeting_linking_threshold: Some(d.cross_meeting_linking_threshold),
        max_speakers: Some(d.max_speakers),
        video_ocr_enabled: Some(d.video_ocr_enabled),
    })
}

impl ServerClient {
    /// The daemon is spoken to directly for start/stop, with its token.
    pub async fn capture_start(&self, body: CaptureStartBody) -> Result<(), ServerError> {
        let url = format!("{}/capture/start", self.capture.base_url());
        let request = self
            .capture
            .authorize(self.http()?.post(url).json(&body))
            .await;
        Self::check(request.send().await, "POST /capture/start")
            .await
            .map(|_| ())
    }

    pub async fn capture_stop(&self) -> Result<(), ServerError> {
        let url = format!("{}/capture/stop", self.capture.base_url());
        let request = self.capture.authorize(self.http()?.post(url)).await;
        Self::check(request.send().await, "POST /capture/stop")
            .await
            .map(|_| ())
    }
}

#[expect(
    clippy::allow_attributes,
    reason = "server_client is compiled separately for each desktop binary"
)]
#[allow(
    dead_code,
    reason = "only the Peel binary requests generation-bound meeting controls"
)]
impl ServerClient {
    pub fn local_recorder(mut self) -> Result<Self, ServerError> {
        self.local_owner_base()?;
        Self::local_base(self.capture.base_url())?;
        let http = http_client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|error| ServerError::Client(Arc::new(error)))?;
        self.http = Ok(http);
        Ok(self)
    }

    async fn capture_json<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, ServerError> {
        let request = self.capture.authorize(request).await;
        let response = Self::check(request.send().await, "Meeting recording").await?;
        Self::decode(response, "Meeting recording").await
    }
    pub async fn active_session(&self) -> Result<Option<CaptureSession>, ServerError> {
        let url = format!("{}/capture/session", self.capture.base_url());
        self.capture_json(self.http()?.get(url).timeout(Duration::from_secs(5)))
            .await
    }
    pub async fn start_session(
        &self,
        body: CaptureStartBody,
    ) -> Result<CaptureSession, ServerError> {
        let url = format!("{}/capture/session", self.capture.base_url());
        self.capture_json(self.http()?.post(url).json(&body)).await
    }
    pub async fn stop_session(&self, id: &CaptureSession) -> Result<EpochMs, ServerError> {
        #[derive(serde::Deserialize)]
        struct Receipt {
            meeting_id: String,
            ended_at_ms: f64,
        }
        let url = format!("{}/capture/session/stop", self.capture.base_url());
        let response: Receipt = self.capture_json(self.http()?.post(url).json(id)).await?;
        if response.meeting_id != id.meeting_id {
            return Err(ServerError::Invalid(
                "Capture returned a different meeting.",
            ));
        }
        EpochMs::from_f64_floor(response.ended_at_ms)
            .map_err(|_| ServerError::Invalid("Invalid recording end time."))
    }
}
