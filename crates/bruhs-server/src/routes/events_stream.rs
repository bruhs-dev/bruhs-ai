//! GET /api/events/stream (`bruhs_models::api::live_events`): saved usage
//! revisions for the server's own usage page (`agent_extensions.html`).

use crate::sse::{Event, KeepAlive, Sse};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
};
use bruhs_models::api::live_events::USAGE;
use futures_core::Stream;
use futures_util::StreamExt as _;
use std::{convert::Infallible, sync::Arc};

/// GET /api/events/stream: one `usage` frame on open, then one whenever
/// saved usage changes. Only the owner's own pages receive frames; the
/// page's `EventSource` sends the owner token as `?owner=` (BNLE-91).
pub async fn get_events_stream(
    State(config): State<Arc<crate::config::Config>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let owner = config.access.owner_stream(&headers, query.as_deref());
    Sse::new(usage_changes(owner).map(|frame| frame.map(|event| event.event(USAGE))))
        .keep_alive(KeepAlive::default())
}

fn usage_changes(owner: bool) -> impl Stream<Item = Result<Event, Infallible>> {
    bruhs_stream::generate(|out| async move {
        use bruhs_core::agent_extensions::{directory, watch_usage_at};
        if !owner {
            return;
        }
        let Ok(root) = directory() else {
            return;
        };
        let mut changes = watch_usage_at(root);
        while let Some(version) = changes.next().await {
            if let Ok(event) = Event::default().json_data(version) {
                out.emit(Ok(event)).await;
            }
        }
    })
}

/// Agent update counts: one frame on open, then one per change (coalesced).
/// Without `owner`, owner card details are left out of each frame.
pub(crate) fn reactive_signals(
    runtime: Option<bruhs_core::reactive::ReactiveRuntime>,
    owner: bool,
) -> impl Stream<Item = Result<Event, Infallible>> {
    bruhs_stream::generate(|out| async move {
        let Some(runtime) = runtime else {
            return;
        };
        let mut changes = runtime.watch_changes();
        let mut previous = None;
        loop {
            let signal = runtime.outbox_signal().await.map(|signal| {
                if owner {
                    signal
                } else {
                    signal.without_owner_details()
                }
            });
            match signal {
                Ok(signal) if previous.as_ref() != Some(&signal) => {
                    if let Ok(event) = Event::default().json_data(&signal) {
                        out.emit(Ok(event)).await;
                    }
                    previous = Some(signal);
                }
                Ok(_) => {}
                Err(error) => tracing::warn!("Agent update counts are unavailable: {error}"),
            }
            if changes.changed().await.is_err() {
                return;
            }
            // Many changes land together when a run finishes.
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            changes.borrow_and_update();
        }
    })
}

#[cfg(test)]
mod tests;
