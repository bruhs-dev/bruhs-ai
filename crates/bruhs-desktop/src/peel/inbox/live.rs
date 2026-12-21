use super::{Cancel, InboxService, ServerClient, SseMessage};
use bruhs_models::mail::{MailStreamEvent, MAIL_EVENTS_STREAM};
use bruhs_peel::chat::mail::Update;
use std::sync::{Arc, OnceLock};
use tokio::{
    runtime::Handle,
    sync::{mpsc, Mutex},
};

#[cfg(test)]
#[path = "live/tests.rs"]
mod tests;

type Server = Arc<OnceLock<Option<Arc<ServerClient>>>>;

pub(super) fn listen(service: InboxService, runtime: Handle, server: Server) -> InboxService {
    service.with_mail_events(move || {
        let stream = Arc::new(Mutex::new(Stream::start(&runtime, server.clone())));
        move || {
            let stream = stream.clone();
            async move { stream.lock().await.next().await }
        }
    })
}

struct Stream {
    rx: mpsc::Receiver<SseMessage<MailStreamEvent>>,
    _cancel: Cancel,
}

impl Stream {
    fn start(runtime: &Handle, server: Server) -> Self {
        let (tx, rx) = mpsc::channel(128);
        let task = runtime.spawn(async move {
            let client = server.get_or_init(|| ServerClient::from_env().ok().map(Arc::new));
            if let Some(client) = client {
                client
                    .clone()
                    .run_sse::<MailStreamEvent>(MAIL_EVENTS_STREAM.into(), tx)
                    .await;
            }
        });
        Self {
            rx,
            _cancel: Cancel(task.abort_handle()),
        }
    }

    async fn next(&mut self) -> Option<Vec<Update>> {
        let mut messages = Vec::new();
        if self.rx.recv_many(&mut messages, 64).await == 0 {
            return None;
        }
        Some(
            messages
                .into_iter()
                .map(|message| match message {
                    SseMessage::Event(event) => Update::Event(event),
                    SseMessage::Undecodable => Update::Unreadable,
                    SseMessage::Disconnected => Update::Disconnected,
                })
                .collect(),
        )
    }
}
