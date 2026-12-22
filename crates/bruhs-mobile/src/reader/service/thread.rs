use super::*;
use bruhs_mobile_client::client::FeedError;
use bruhs_models::mobile::MobileThreadSnapshot;
use bruhs_peel::companion::live::{Feed, Watch};
use std::{
    sync::OnceLock,
    task::{ready, Context, Poll},
    time::Duration,
};
use tokio::{runtime::Handle, sync::mpsc, task::JoinHandle};

type Update = Result<MobileThreadSnapshot, FeedError>;

struct Subscription {
    task: JoinHandle<()>,
    receiver: mpsc::Receiver<Update>,
    expiry: Arc<OnceLock<i64>>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Feed for Subscription {
    fn poll_frame(&mut self, cx: &mut Context<'_>) -> Poll<Result<MobileThreadSnapshot, Failure>> {
        let update = ready!(self.receiver.poll_recv(cx));
        Poll::Ready(match update {
            Some(Err(FeedError::Revoked)) => Err(Failure::Access),
            Some(Ok(snapshot)) if self.expiry.get().is_some_and(|end| *end > now_ms()) => {
                Ok(snapshot)
            }
            Some(Ok(_)) => Err(Failure::Access),
            None | Some(Err(_)) => Err(Failure::Unavailable),
        })
    }
}

pub(super) fn expiry(
    initial: &MobileDevice,
    fresh: &MobileDevice,
    host: Option<i64>,
) -> Result<i64, Failure> {
    let end = initial
        .expires_at_ms
        .min(fresh.expires_at_ms)
        .min(host.unwrap_or(i64::MAX));
    if initial.id.is_nil()
        || fresh.id != initial.id
        || !initial.scopes.is_subset(&fresh.scopes)
        || end <= now_ms()
        || [initial, fresh]
            .iter()
            .any(|d| d.revoked || !d.scopes.contains(&MobileScope::Read))
    {
        return Err(Failure::Access);
    }
    Ok(end)
}

pub(super) fn watch(
    runtime: Handle,
    client: Arc<HostClient<HttpsTransport>>,
    device: &MobileDevice,
) -> Watch {
    let initial = device.clone();
    Arc::new(move |page| {
        let (tx, receiver) = mpsc::channel(1);
        let client = client.clone();
        let initial = initial.clone();
        let deadline = Arc::new(OnceLock::new());
        let validated = deadline.clone();
        let task = runtime.spawn(async move {
            let result = async {
                validate_saved(client.host())?;
                let fresh = authorize(&client).await?;
                validate_saved(client.host())?;
                let end = expiry(&initial, &fresh, client.host().expires_at_ms)?;
                let remaining = u64::try_from(end.saturating_sub(now_ms())).map_err(|_| Failure::Access)?;
                validated.set(end).map_err(|_| Failure::Access)?;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(remaining)) => Err(Failure::Access),
                    _ = client.follow_thread(Arc::unwrap_or_clone(page), tx.clone()) => Ok(()),
                }
            }.await;
            if let Err(reason) = result {
                let error = if reason == Failure::Unavailable { FeedError::Retry } else { FeedError::Revoked };
                let _ = tx.send(Err(error)).await;
            }
        });
        Box::new(Subscription {
            task,
            receiver,
            expiry: deadline,
        })
    })
}

#[cfg(test)]
mod tests;
