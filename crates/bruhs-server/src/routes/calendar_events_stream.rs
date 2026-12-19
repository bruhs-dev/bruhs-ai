//! SSE bridge from the SyncEngine broadcast channel to subscribed web
//! clients. Emits one `CalendarSyncEvent`-as-JSON per event. A subscriber
//! whose receiver buffer overflowed has lost events; it asks the engine for
//! a full resync, which replays every event in the sync window (upserts and
//! deletes are idempotent on the client).

use crate::sse::{Event, KeepAlive, Sse};
use axum::extract::State;
use bruhs_core::AppState;
use futures_core::Stream;
use std::convert::Infallible;
use std::sync::Arc;

/// GET /api/calendar/events/stream
pub async fn get_events_stream(
    State(state): State<Arc<AppState>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(event_stream(state)).keep_alive(KeepAlive::default())
}

pub(crate) fn event_stream(state: Arc<AppState>) -> impl Stream<Item = Result<Event, Infallible>> {
    let mut rx = state.google_calendar().subscribe();
    bruhs_stream::generate(|out| async move {
        // Handshake: emit a `stream_opened` frame so subscribers can
        // confirm the connection without waiting for the next tick.
        out.emit(Ok(Event::default().data(r#"{"kind":"stream_opened"}"#)))
            .await;
        loop {
            match rx.recv().await {
                Ok(event) => match Event::default().json_data(&event) {
                    Ok(frame) => out.emit(Ok(frame)).await,
                    // Never send an empty frame the client cannot parse.
                    Err(error) => tracing::error!("calendar event not serializable: {error}"),
                },
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!(
                        "calendar SSE subscriber lagged by {skipped} events; requesting a full resync"
                    );
                    state.google_calendar().force_full_sync();
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

#[cfg(test)]
mod tests;
