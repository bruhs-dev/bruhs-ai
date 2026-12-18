//! Required processing stages fail closed even when their blocking worker panics
//! or is cancelled. Never forward a panic payload into a meeting event.
use crate::state::CaptureState;
use std::fmt::Display;

#[derive(Debug, thiserror::Error)]
pub(super) enum WorkerFailure<E> {
    #[error("{0}")]
    Operation(E),
    #[error("processing worker was cancelled; recording files were retained")]
    Cancelled,
    #[error("processing worker stopped unexpectedly; recording files were retained")]
    Panicked,
}

pub(super) async fn finish_required<T, E: Display>(
    state: &CaptureState,
    meeting_id: &str,
    started_at_ms: f64,
    stage: &'static str,
    joined: Result<Result<T, E>, tokio::task::JoinError>,
) -> Result<T, WorkerFailure<E>> {
    let result = match joined {
        Ok(result) => result.map_err(WorkerFailure::Operation),
        Err(error) if error.is_cancelled() => Err(WorkerFailure::Cancelled),
        Err(_) => Err(WorkerFailure::Panicked),
    };
    if let Err(error) = &result {
        tracing::warn!(stage, "required capture processing failed: {error}");
        fail(
            state,
            meeting_id,
            started_at_ms,
            format!("{stage} failed: {error}"),
        )
        .await;
    }
    result
}

pub(super) async fn fail(
    state: &CaptureState,
    meeting_id: &str,
    started_at_ms: f64,
    message: String,
) {
    let failed_at_ms = bruhs_models::EpochMs::now().as_f64().max(started_at_ms);
    if let Err(error) = state
        .recovery
        .record_failure(meeting_id, started_at_ms, failed_at_ms)
        .await
    {
        tracing::warn!("processing failure recovery could not be saved: {error}");
        state.emit(bruhs_models::MeetingEvent::CaptureWarning {
            meeting_id: meeting_id.into(),
            message: "Meeting processing failed and its recovery status could not be saved. Keep the recording files and check this meeting before closing the app.".into(),
        });
    }
    state.emit(bruhs_models::MeetingEvent::CaptureError {
        meeting_id: meeting_id.into(),
        message,
    });
}

pub(super) async fn finish_final<E: Display>(
    state: &CaptureState,
    meeting_id: &str,
    started_at_ms: f64,
    joined: Result<Result<(), E>, tokio::task::JoinError>,
) {
    if finish_required(state, meeting_id, started_at_ms, "final transcript", joined)
        .await
        .is_ok()
    {
        crate::recovery::announce_speakers_assigned(state, meeting_id.into()).await;
        state.emit(bruhs_models::MeetingEvent::TranscriptionCompleted {
            meeting_id: meeting_id.into(),
        });
    }
}

#[cfg(test)]
mod tests;
