//! Per-grant feed. The global watch only wakes us. Never expose its value or
//! emit an event for an unrelated task. Re-project on every wake and expiry.
use super::*;
use bruhs_sync::{Update, View, CURSOR, EVENT, PROJECT_LIMIT};
use std::time::Duration;

pub(super) async fn subscribe(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Path(id): Path<ThreadId>,
) -> Result<impl IntoResponse, AppError> {
    let token = token(&headers)?;
    let cursor = headers
        .get(CURSOR)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let mut replay =
        bruhs_core::remote_replay::Replay::new(state.workbench_dir.as_deref(), &token, id.as_str());
    let checkpoint = replay.lookup(cursor).await;
    let mut changes = state.runtime.changes();
    let first = state.runtime.project_thread(&token, &id).await?;
    let mut sent = View::encode(&first, PROJECT_LIMIT).map_err(|_| {
        AppError::BadRequest("This conversation exceeds the linked view limit.".into())
    })?;
    let initial = checkpoint
        .as_ref()
        .map_or_else(|| sent.initial(cursor), |c| sent.resume(cursor, c));
    replay.remember(&sent);
    let stream = bruhs_stream::generate(|out| async move {
        let frame = |change: Update| {
            Event::default()
                .event(EVENT)
                .json_data(change)
                .map(Ok::<_, Infallible>)
        };
        let Ok(event) = frame(initial) else { return };
        out.emit(event).await;
        loop {
            tokio::select! {
                result=changes.changed()=>{
                    if result.is_err(){return}
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    changes.borrow_and_update();
                }
                ()=tokio::time::sleep(Duration::from_secs(10))=>{}
            }
            let current = state.runtime.project_thread(&token, &id).await;
            let update = match current {
                Err(CoordinationError::Unauthorized | CoordinationError::NotFound(_)) => {
                    Update::Revoked
                }
                Err(_) => Update::Retry,
                Ok(view) => match View::encode(&view, PROJECT_LIMIT) {
                    Ok(next) => {
                        replay.remember(&next);
                        let Some(change) = sent.change(&next) else {
                            continue;
                        };
                        sent = next;
                        change
                    }
                    Err(_) => Update::Retry,
                },
            };
            let end = matches!(update, Update::Revoked | Update::Retry);
            let Ok(event) = frame(update) else { return };
            out.emit(event).await;
            if end {
                return;
            }
        }
    });
    Ok((
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::default().interval(Duration::from_secs(10))),
    ))
}
