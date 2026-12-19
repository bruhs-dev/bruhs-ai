//! GET /api/capture/status — surfaces whether bruhs-capture is running
//! and (if so) what it's capturing.

use axum::{extract::Extension, Json};
use bruhs_core::capture_client::{self, CaptureClientError, DaemonEndpoint};
use bruhs_core::DaemonStatus;
use bruhs_models::api::{ActiveRecording, CaptureStatus, RunningCapture, SystemAudioPermission};
use bruhs_models::ids::MeetingId;
use bruhs_models::EpochMs;
use std::sync::Arc;

use crate::error::AppError;

/// The capture daemon (an `Extension` so tests can point it at a fake one).
pub type Daemon = Extension<Arc<DaemonEndpoint>>;

/// The daemon refused the server's token (missing, stale or from another
/// daemon): this server's misconfiguration, reported as 502 so a client
/// never sees a 401 for the server's own credential.
fn token_refused() -> AppError {
    AppError::BadGateway {
        message: "capture daemon rejected the server's token; restart the capture daemon or \
                  check BRUHS_CAPTURE_TOKEN_FILE"
            .into(),
        source: None,
    }
}

/// GET /api/capture/status — the shared [`CaptureStatus`] (its wire shape is
/// the flat object this route has always sent). A daemon that is not running
/// or not reachable is `running: false`; one that answers but refuses the
/// server's token, or answers with anything else than its status, is 502
/// with an explanatory error, so clients never report a running daemon
/// as off.
pub async fn get_capture_status(
    Extension(daemon): Daemon,
) -> Result<Json<CaptureStatus>, AppError> {
    match capture_client::fetch_status_from(&daemon).await {
        Ok(status) => Ok(Json(running(status))),
        Err(CaptureClientError::NotRunning) => Ok(Json(CaptureStatus::NotRunning)),
        Err(CaptureClientError::Status { status: 401, .. }) => Err(token_refused()),
        Err(error) => Err(AppError::bad_gateway(
            "capture daemon status request failed",
            error,
        )),
    }
}

fn running(status: DaemonStatus) -> CaptureStatus {
    let recording = if status.recording {
        let meeting_id = status.meeting_id.map(MeetingId::try_from);
        let started_at_ms = status.started_at_ms.map(EpochMs::from_f64_floor);
        match (meeting_id, started_at_ms) {
            (Some(Ok(meeting_id)), Some(Ok(started_at_ms))) => Some(ActiveRecording {
                meeting_id,
                started_at_ms,
            }),
            (meeting_id, started_at_ms) => {
                tracing::warn!(
                    "capture daemon reports a recording without a usable meeting id \
                     ({meeting_id:?}) or start time ({started_at_ms:?})"
                );
                None
            }
        }
    } else {
        None
    };
    // An unknown permission string reads as Unknown rather than failing.
    let system_audio_permission =
        serde_json::from_value(serde_json::Value::String(status.system_audio_permission))
            .unwrap_or(SystemAudioPermission::Unknown);
    CaptureStatus::Running(RunningCapture {
        recording,
        system_audio_permission,
        system_audio_capturing: status.system_audio_capturing,
    })
}

#[cfg(test)]
mod tests;
