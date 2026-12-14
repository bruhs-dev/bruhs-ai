//! Live foreground reads use the same broker, limits and scopes as a page read.
use super::*;
use bruhs_sync::{Update, View, EVENT};

pub(super) fn subscribe(
    broker: MobileBroker,
    lease: MobileLease,
    read: MobileRead,
    cursor: String,
) -> Response {
    let mut grants = lease.changes();
    let mut failures = lease.failures();
    let deadline = tokio::time::Instant::now() + lease.remaining().unwrap_or_default();
    let stream = bruhs_stream::generate(|out| async move {
        let mut replay = match &read {
            MobileRead::Thread { thread_id, .. } => Some(lease.replay(thread_id)),
            _ => None,
        };
        let checkpoint = if let Some(log) = &replay {
            log.lookup(&cursor).await
        } else {
            None
        };
        let (signal, mut changes) = tokio::sync::watch::channel(());
        let mut observer = Some(signal);
        let mut sent: Option<View> = None;
        let mut observing = true;
        loop {
            // Rebind to whichever terminal is active on the next read.
            // Dropping the previous receiver releases its GPUI subscriptions.
            if matches!(read, MobileRead::Terminal | MobileRead::Console) && sent.is_some() {
                let (signal, receiver) = tokio::sync::watch::channel(());
                changes = receiver;
                observer = Some(signal);
                observing = true;
            }
            let result = broker
                .read_observing(lease.clone(), read.clone(), observer.take())
                .await;
            let next = match (&read, result) {
                (MobileRead::Thread { thread_id, .. }, Ok(MobileReadReply::Thread(view)))
                    if view.thread.id == *thread_id =>
                {
                    View::encode(&view, RESPONSE_BYTES).ok()
                }
                (MobileRead::Console, Ok(MobileReadReply::Console(view))) => {
                    View::encode(&view, RESPONSE_BYTES).ok()
                }
                (MobileRead::Terminal, Ok(MobileReadReply::Terminal(view))) => {
                    View::encode(&view, RESPONSE_BYTES).ok()
                }
                _ => None,
            };
            let update = if lease.check(read.scope()).is_err() {
                Some(Update::Revoked)
            } else if let Some(next) = next {
                if let Some(log) = replay.as_mut() {
                    log.remember(&next);
                }
                let update = match &sent {
                    None => Some(
                        checkpoint
                            .as_ref()
                            .map_or_else(|| next.initial(&cursor), |c| next.resume(&cursor, c)),
                    ),
                    Some(last) => last.change(&next),
                };
                sent = Some(next);
                update
            } else {
                Some(Update::Retry)
            };
            if let Some(update) = update {
                let end = matches!(update, Update::Retry | Update::Revoked);
                let Ok(frame) = Event::default().event(EVENT).json_data(update) else {
                    return;
                };
                out.emit(Ok::<_, Infallible>(frame)).await;
                if end {
                    return;
                }
            }
            let refresh = tokio::time::Instant::now() + Duration::from_secs(10);
            loop {
                tokio::select! {
                    result=changes.changed(), if observing=>{
                        if result.is_err(){ observing=false; continue; }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        changes.borrow_and_update();
                        break;
                    }
                    _=grants.changed()=>{},
                    _=failures.changed()=>{},
                    ()=tokio::time::sleep_until(deadline)=>{},
                    ()=tokio::time::sleep_until(refresh)=>break,
                    ()=tokio::time::sleep(Duration::from_secs(1)), if !observing=>break,
                }
                if lease.check(read.scope()).is_err() {
                    break;
                }
            }
        }
    });
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response();
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}
