//! The live mail stream: which mailboxes changed, as small hints.

use super::runtime;
use crate::{
    config::Config,
    error::AppError,
    sse::{Event, KeepAlive, Sse},
};
use axum::{
    extract::{RawQuery, State},
    http::HeaderMap,
};
use bruhs_core::{mail::MailRuntime, AppState};
use bruhs_models::mail::{MailStreamEvent, MailboxRevision, MAIL_EVENTS_STREAM};
use futures_core::Stream;
use std::{
    collections::BTreeMap,
    convert::Infallible,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::broadcast::error::RecvError;

/// A mailbox's frames are at least this far apart, and its changes within
/// the span coalesce into one frame.
const WINDOW: Duration = Duration::from_millis(250);

pub(super) fn router() -> axum::Router<crate::config::ServerState> {
    axum::Router::new().route(MAIL_EVENTS_STREAM, axum::routing::get(stream))
}

/// GET /api/mail/events/stream: `stream_opened`, then one `mailbox_changed`
/// hint per changed mailbox. Only the owner receives frames; the desktop
/// app sends its owner token as the header, a page sends `?owner=`.
async fn stream(
    State(state): State<Arc<AppState>>,
    State(config): State<Arc<Config>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    let owner = config.access.owner_stream(&headers, query.as_deref());
    let runtime = runtime(&state)?.clone();
    Ok(Sse::new(mail_events(runtime, owner, WINDOW)).keep_alive(KeepAlive::default()))
}

fn frame(event: &MailStreamEvent) -> Option<Event> {
    match Event::default().json_data(event) {
        Ok(frame) => Some(frame),
        Err(error) => {
            tracing::error!("mail event not serializable: {error}");
            None
        }
    }
}

/// `stream_opened`, then the newest revision of each changed mailbox, sent
/// `window` after its first change since the last frame. A subscriber that
/// fell behind gets a fresh `stream_opened`: it should refetch everything.
pub(crate) fn mail_events(
    runtime: MailRuntime,
    owner: bool,
    window: Duration,
) -> impl Stream<Item = Result<Event, Infallible>> {
    bruhs_stream::generate(move |out| async move {
        if !owner {
            return;
        }
        let mut changes = runtime.subscribe_mailbox_changes();
        if let Some(opened) = frame(&MailStreamEvent::StreamOpened) {
            out.emit(Ok(opened)).await;
        }
        // Mailbox -> newest revision and when it is sent.
        let mut pending: BTreeMap<String, (i64, Instant)> = BTreeMap::new();
        loop {
            let next_due = pending.values().map(|(_, due)| *due).min();
            tokio::select! {
                received = changes.recv() => match received {
                    Ok(change) => {
                        pending
                            .entry(change.mailbox_id)
                            .and_modify(|(revision, _)| {
                                *revision = (*revision).max(change.revision);
                            })
                            .or_insert((change.revision, Instant::now() + window));
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        tracing::warn!("mail stream subscriber lagged by {skipped} hints");
                        pending.clear();
                        if let Some(opened) = frame(&MailStreamEvent::StreamOpened) {
                            out.emit(Ok(opened)).await;
                        }
                    }
                    Err(RecvError::Closed) => return,
                },
                () = async {
                    match next_due {
                        Some(due) => tokio::time::sleep_until(due.into()).await,
                        None => std::future::pending().await,
                    }
                } => {
                    let now = Instant::now();
                    let due: Vec<String> = pending
                        .iter()
                        .filter(|(_, (_, at))| *at <= now)
                        .map(|(mailbox, _)| mailbox.clone())
                        .collect();
                    for mailbox in due {
                        if let Some((revision, _)) = pending.remove(&mailbox) {
                            let event = MailStreamEvent::MailboxChanged(MailboxRevision {
                                mailbox_id: mailbox,
                                revision,
                            });
                            if let Some(changed) = frame(&event) {
                                out.emit(Ok(changed)).await;
                            }
                        }
                    }
                }
            }
        }
    })
}
