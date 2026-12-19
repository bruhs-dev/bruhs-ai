//! A bruh's Computer: its state, the owner's requests and the live view.
//!
//! The live view is a WebSocket to the server's screencast route. It sends
//! no `Origin` header, as a native client, which the route allows. It runs
//! on the desktop's tokio runtime: frames and messages come out of
//! [`Screencast::events`], and acknowledgements and owner input queue to
//! the socket task. Dropping the [`Screencast`] closes the socket.
use super::{ServerClient, ServerError, REQUEST_TIMEOUT};
use bruhs_models::crew::{LIVE_VIEW_NEEDS_HTTP, LIVE_VIEW_UNREACHABLE};
use bruhs_models::local_tools::{
    screencast_url, ComputerInput, ComputerRequest, ComputerState, ScreencastClientMessage,
    ScreencastMessage, FRAME_ACK,
};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::{self, protocol::WebSocketConfig, Message};

/// The largest message the live view reads: one JPEG frame or a state.
const MAX_MESSAGE_BYTES: usize = 16 << 20;
/// Messages read ahead of the view. The server sends one frame at a time.
const EVENT_QUEUE: usize = 16;
/// A stalled peer must not accumulate input indefinitely. If a complete
/// input sequence no longer fits, disconnect rather than drop a key-up.
const INPUT_QUEUE: usize = 256;

/// What the live view hears from the server.
#[derive(Debug, Clone, PartialEq)]
pub enum ScreencastEvent {
    /// One JPEG frame. Call [`Screencast::ack`] once it is decoded.
    Frame(Vec<u8>),
    State(ComputerState),
    Error(String),
    /// The socket closed; open another to go on watching. A closed
    /// channel (`events.recv()` failing) means the same, since this last
    /// event is dropped when the queue is full.
    Closed,
}

/// What the view queues for the socket.
#[derive(Debug)]
enum Outgoing {
    Ack,
    Input(ComputerInput),
}

/// An open live view. Dropping it closes the socket.
pub struct Screencast {
    pub events: async_channel::Receiver<ScreencastEvent>,
    outgoing: async_channel::Sender<Outgoing>,
    overflow: Arc<Notify>,
}

impl Screencast {
    fn enqueue(&self, message: Outgoing) {
        if let Err(async_channel::TrySendError::Full(_)) = self.outgoing.try_send(message) {
            // Closing a channel still permits draining queued inputs. An overflow
            // invalidates the sequence, whereas ordinary drop must flush it.
            self.overflow.notify_one();
            self.outgoing.close();
            self.events.close();
        }
    }

    /// The last frame is decoded: the server may send the next.
    pub(crate) fn ack(&self) {
        self.enqueue(Outgoing::Ack);
    }

    /// Owner input for the page.
    pub(crate) fn send(&self, input: ComputerInput) {
        self.enqueue(Outgoing::Input(input));
    }
}

impl Drop for Screencast {
    fn drop(&mut self) {
        self.outgoing.close();
    }
}

impl ServerClient {
    fn computer_url(&self, agent_id: &str) -> Result<reqwest::Url, ServerError> {
        let mut url = reqwest::Url::parse(&self.base)
            .map_err(|_| ServerError::Invalid("Invalid local server URL"))?;
        url.path_segments_mut()
            .map_err(|()| ServerError::Invalid("Invalid local server URL"))?
            .pop_if_empty()
            .extend(["api", "reactive", "agents", agent_id, "computer"]);
        Ok(url)
    }

    /// A bruh's Computer as the service has it now.
    pub async fn computer_state(&self, agent_id: &str) -> Result<ComputerState, ServerError> {
        let url = self.computer_url(agent_id)?;
        let request = "Read the bruh's computer";
        let response = Self::check(self.http()?.get(url).send().await, request).await?;
        Self::decode(response, request).await
    }

    /// Open, close, take control of, hand back or open a window for a
    /// bruh's Computer.
    pub async fn computer_request(
        &self,
        agent_id: &str,
        request: &ComputerRequest,
    ) -> Result<ComputerState, ServerError> {
        let url = self.computer_url(agent_id)?;
        let label = "Change the bruh's computer";
        let response =
            Self::check(self.http()?.post(url).json(request).send().await, label).await?;
        Self::decode(response, label).await
    }

    /// Open the live view of browser `session_id`. Must run on the tokio
    /// runtime, which then runs the socket.
    pub(crate) async fn screencast(&self, session_id: &str) -> Result<Screencast, ServerError> {
        let url = screencast_url(&self.base, session_id);
        // Built without TLS: the desktop talks to a local server.
        if !url.starts_with("ws://") {
            return Err(ServerError::Invalid(LIVE_VIEW_NEEDS_HTTP));
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        // The live view is owner only, so it carries this launch's owner
        // token (BNLE-91).
        let mut request = tungstenite::client::IntoClientRequest::into_client_request(url)
            .map_err(|_| ServerError::Invalid(LIVE_VIEW_UNREACHABLE))?;
        if let Some(token) = self
            .owner_token()
            .and_then(|token| tungstenite::http::HeaderValue::from_str(&token).ok())
        {
            request
                .headers_mut()
                .insert(bruhs_core::owner_token::HEADER, token);
        }
        let connected = tokio::time::timeout(
            REQUEST_TIMEOUT,
            tokio_tungstenite::connect_async_with_config(request, Some(config), true),
        )
        .await;
        let socket = match connected {
            Ok(Ok((socket, _))) => socket,
            Ok(Err(tungstenite::Error::Http(response))) => {
                return Err(refused(&response));
            }
            Ok(Err(error)) => {
                tracing::debug!("Open the live view: {error}");
                return Err(ServerError::Invalid(LIVE_VIEW_UNREACHABLE));
            }
            Err(_) => {
                tracing::debug!("Open the live view: timed out");
                return Err(ServerError::Invalid(LIVE_VIEW_UNREACHABLE));
            }
        };
        let (events_tx, events) = async_channel::bounded(EVENT_QUEUE);
        let (outgoing, outgoing_rx) = async_channel::bounded(INPUT_QUEUE);
        let overflow = Arc::new(Notify::new());
        tokio::spawn(pump(socket, events_tx, outgoing_rx, Arc::clone(&overflow)));
        Ok(Screencast {
            events,
            outgoing,
            overflow,
        })
    }
}

/// The server answered the upgrade with a refusal, such as four viewers
/// already watching; its body says why.
fn refused(response: &tungstenite::http::Response<Option<Vec<u8>>>) -> ServerError {
    let code = reqwest::StatusCode::from_u16(response.status().as_u16())
        .unwrap_or(reqwest::StatusCode::BAD_GATEWAY);
    let body = response
        .body()
        .as_deref()
        .map(|body| String::from_utf8_lossy(body).into_owned())
        .unwrap_or_default();
    ServerError::Status {
        request: "Open the live view".into(),
        code,
        body,
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Read frames and messages into `events`; write what the view queues.
/// Ends when either side closes.
async fn pump(
    socket: Socket,
    events: async_channel::Sender<ScreencastEvent>,
    outgoing: async_channel::Receiver<Outgoing>,
    overflow: Arc<Notify>,
) {
    let (mut write, mut read) = socket.split();
    loop {
        tokio::select! {
            message = read.next() => {
                let event = match message {
                    Some(Ok(Message::Binary(frame))) => ScreencastEvent::Frame(Vec::from(frame)),
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ScreencastMessage>(&text) {
                            Ok(ScreencastMessage::State(state)) => ScreencastEvent::State(state),
                            Ok(ScreencastMessage::Error { error }) => ScreencastEvent::Error(error),
                            // A newer server's message this app doesn't know.
                            Ok(ScreencastMessage::Other) => continue,
                            Err(error) => {
                                tracing::debug!("Live view message skipped: {error}");
                                continue;
                            }
                        }
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                };
                if events.send(event).await.is_err() {
                    break;
                }
            }
            queued = outgoing.recv() => {
                let message = match queued {
                    Ok(Outgoing::Ack) => Message::text(FRAME_ACK),
                    Ok(Outgoing::Input(input)) => {
                        match serde_json::to_string(&ScreencastClientMessage::Input { input }) {
                            Ok(text) => Message::text(text),
                            Err(error) => {
                                tracing::debug!("Live view input skipped: {error}");
                                continue;
                            }
                        }
                    }
                    // The view has gone.
                    Err(_) => {
                        let _ = tokio::time::timeout(REQUEST_TIMEOUT, write.close()).await;
                        return;
                    }
                };
                // Check the stored signal before polling a ready write, and
                // interrupt any blocked write as soon as the queue overflows.
                tokio::select! {
                    biased;
                    _ = overflow.notified() => break,
                    sent = tokio::time::timeout(REQUEST_TIMEOUT, write.send(message)) => {
                        if !matches!(sent, Ok(Ok(()))) {
                            break;
                        }
                    }
                }
            }
        }
    }
    let _ = events.try_send(ScreencastEvent::Closed);
}

#[cfg(test)]
#[path = "computer/tests.rs"]
mod tests;
