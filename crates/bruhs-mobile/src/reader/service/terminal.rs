use super::*;
use bruhs_mobile_client::client::{FeedError, TerminalDisplay};
#[cfg(feature = "peel-actions")]
use bruhs_models::mobile::RESPONSE_BYTES;
use bruhs_models::Uuid;
use bruhs_peel::companion::pages::terminal::{Feed, Watch};
use std::{
    sync::OnceLock,
    task::{ready, Context, Poll},
    time::Duration,
};
use tokio::{runtime::Handle, sync::mpsc, task::JoinHandle};

type Update = Result<Option<TerminalDisplay>, FeedError>;

#[derive(Clone, Copy)]
struct Grant {
    device: Uuid,
    expiry: i64,
    control: bool,
}

impl Grant {
    fn initial(device: &MobileDevice, host_expiry: Option<i64>) -> Option<Self> {
        let expiry = device.expires_at_ms.min(host_expiry.unwrap_or(i64::MAX));
        if device.id == Uuid::nil()
            || device.revoked
            || expiry <= now_ms()
            || !device.scopes.contains(&MobileScope::Read)
            || !device.scopes.contains(&MobileScope::Terminal)
        {
            return None;
        }
        Some(Self {
            device: device.id,
            expiry,
            control: cfg!(feature = "peel-actions")
                && device.scopes.contains(&MobileScope::TerminalInput),
        })
    }

    fn revalidate(self, fresh: &MobileDevice) -> Result<Self, Failure> {
        let mut grant = Self::initial(fresh, Some(self.expiry))
            .filter(|grant| grant.device == self.device)
            .ok_or(Failure::Access)?;
        grant.control &= self.control;
        Ok(grant)
    }
}

struct TerminalFeed {
    task: JoinHandle<()>,
    receiver: mpsc::Receiver<Update>,
    expiry: i64,
    grant: Arc<OnceLock<Grant>>,
    session: Option<Uuid>,
    failure: Option<Failure>,
}

impl Drop for TerminalFeed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TerminalFeed {
    fn expired(&self) -> bool {
        let now = now_ms();
        self.expiry <= now || self.grant.get().is_some_and(|grant| grant.expiry <= now)
    }

    fn accept(&mut self, frame: Option<Update>) -> Result<Option<String>, Failure> {
        self.session = None;
        let frame = match frame {
            Some(Ok(frame)) => frame,
            Some(Err(FeedError::Revoked)) => return Err(Failure::Access),
            Some(Err(_)) | None => return Err(Failure::Unavailable),
        };
        let grant = self.grant.get().ok_or(Failure::Access)?;
        if self.expired() {
            return Err(Failure::Access);
        }
        match frame {
            None => Ok(None),
            Some(TerminalDisplay::Observer(text)) if !grant.control => Ok(Some(text)),
            #[cfg(feature = "peel-actions")]
            Some(TerminalDisplay::Controller(console)) if grant.control => {
                if console.session == Uuid::nil() {
                    return Err(Failure::Access);
                }
                if self.receiver.is_closed() || console.text.len() > RESPONSE_BYTES {
                    return Err(Failure::Unavailable);
                }
                if console.text.is_empty() {
                    return Ok(None);
                }
                self.session = Some(console.session);
                Ok(Some(console.text))
            }
            Some(_) => Err(Failure::Access),
        }
    }
}

impl Feed for TerminalFeed {
    fn session(&self) -> Option<Uuid> {
        self.session
            .filter(|_| !self.expired() && !self.receiver.is_closed() && self.receiver.is_empty())
    }

    fn poll_frame(&mut self, cx: &mut Context<'_>) -> Poll<Result<Option<String>, Failure>> {
        if let Some(reason) = self.failure {
            return Poll::Ready(Err(reason));
        }
        let result = if self.expired() {
            Err(Failure::Access)
        } else {
            let frame = ready!(self.receiver.poll_recv(cx));
            self.accept(frame)
        };
        if let Err(reason) = result {
            self.failure = Some(reason);
            self.session = None;
            self.receiver.close();
            self.task.abort();
        }
        Poll::Ready(result)
    }
}

pub(super) fn watch(
    runtime: Handle,
    client: Arc<HostClient<HttpsTransport>>,
    device: &MobileDevice,
) -> Option<Watch> {
    let initial = Grant::initial(device, client.host().expires_at_ms)?;
    Some(Arc::new(move || {
        let (tx, receiver) = mpsc::channel(1);
        let client = client.clone();
        let grant = Arc::new(OnceLock::new());
        let validated = grant.clone();
        let task = runtime.spawn(async move {
            let result = async {
                validate_saved(client.host())?;
                let fresh = authorize(&client).await?;
                validate_saved(client.host())?;
                let active = initial.revalidate(&fresh)?;
                let remaining = active.expiry.saturating_sub(now_ms());
                if remaining <= 0 {
                    return Err(Failure::Access);
                }
                let deadline =
                    Duration::from_millis(u64::try_from(remaining).map_err(|_| Failure::Access)?);
                validated.set(active).map_err(|_| Failure::Access)?;
                tokio::select! {
                    _ = tokio::time::sleep(deadline) => Err(Failure::Access),
                    _ = client.watch_terminal(active.control,tx.clone()) => Ok(()),
                }
            }
            .await;
            if let Err(failure) = result {
                let error = if failure == Failure::Unavailable {
                    FeedError::Retry
                } else {
                    FeedError::Revoked
                };
                let _ = tx.send(Err(error)).await;
            }
        });
        Box::new(TerminalFeed {
            task,
            receiver,
            expiry: initial.expiry,
            grant,
            session: None,
            failure: None,
        })
    }))
}

#[cfg(test)]
mod tests;
