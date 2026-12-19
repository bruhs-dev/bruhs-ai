use crate::state::CaptureState;
use axum::{extract::State, http::StatusCode, Json};
use bruhs_models::{ActivityMonitorCommand, ActivityMonitorStatus};
use std::sync::Arc;

pub async fn status(State(state): State<Arc<CaptureState>>) -> Json<ActivityMonitorStatus> {
    Json(state.monitor.offer())
}

pub async fn command(
    State(state): State<Arc<CaptureState>>,
    Json(command): Json<ActivityMonitorCommand>,
) -> Result<Json<ActivityMonitorStatus>, (StatusCode, &'static str)> {
    let disabling = matches!(command, ActivityMonitorCommand::Disable { .. });
    let status = state
        .monitor
        .apply(command)
        .map_err(|error| (StatusCode::CONFLICT, error))?;
    if disabling {
        state
            .monitor
            .wait_stopped()
            .await
            .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error))?;
    }
    Ok(Json(status))
}

#[cfg(test)]
mod tests;
