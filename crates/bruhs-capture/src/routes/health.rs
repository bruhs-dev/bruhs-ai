//! Liveness + status endpoints. `/health` is cheap; `/status` returns
//! whether a meeting is currently being captured.

use axum::{extract::State, Json};
use serde::Serialize;
use std::sync::Arc;

use crate::state::CaptureState;

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub ok: bool,
    /// Always `bruhs-capture`: Bruhs.app checks it before adopting a daemon
    /// already on the port.
    pub app: &'static str,
    pub version: &'static str,
    /// The commit this daemon was built from (empty outside a checkout).
    pub build: &'static str,
}

#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub recording: bool,
    pub meeting_id: Option<String>,
    pub started_at_ms: Option<f64>,
    pub system_audio_permission: String, // "granted" | "denied" | "not_determined" | "unsupported"
    pub system_audio_capturing: bool,
}

/// GET /health
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        app: "bruhs-capture",
        version: env!("CARGO_PKG_VERSION"),
        build: env!("BRUHS_BUILD_COMMIT"),
    })
}

/// GET silently checks current grants. Only an explicit setup POST supplies
/// a mode and may invoke a native prompt. Neither endpoint opens a recorder.
#[cfg(target_os = "macos")]
pub async fn meeting_audio_access(
    request: Option<bruhs_models::api::MeetingAudioMode>,
) -> Result<Json<bruhs_models::api::MeetingAudioAccess>, axum::http::StatusCode> {
    tokio::task::spawn_blocking(move || match request {
        Some(mode) => crate::capture::macos::request_audio_access(mode),
        None => crate::capture::macos::audio_access(),
    })
    .await
    .map(Json)
    .map_err(|_| axum::http::StatusCode::INTERNAL_SERVER_ERROR)
}

/// GET /status
pub async fn status(State(state): State<Arc<CaptureState>>) -> Json<StatusResponse> {
    let perm = match state.permission.status().await {
        crate::capture::PermissionStatus::Granted => "granted",
        crate::capture::PermissionStatus::NotDetermined => "not_determined",
        crate::capture::PermissionStatus::Unsupported => "unsupported",
    };
    let capturing = state.has_sys_recorder();
    Json(state.with_current(|cur| match cur {
        Some(s) => StatusResponse {
            recording: true,
            meeting_id: Some(s.meeting_id.clone()),
            started_at_ms: Some(s.started_at_ms),
            system_audio_permission: perm.into(),
            system_audio_capturing: capturing,
        },
        None => StatusResponse {
            recording: false,
            meeting_id: None,
            started_at_ms: None,
            system_audio_permission: perm.into(),
            system_audio_capturing: capturing,
        },
    }))
}

#[cfg(test)]
mod tests;
