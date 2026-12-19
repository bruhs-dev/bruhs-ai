//! The live view of a bruh's browser: Chrome's screencast on a second
//! connection to the page, fanned out to at most [`MAX_VIEWERS`] viewers.
//!
//! The hub keeps only the newest frame. Each viewer has at most one frame
//! in flight and skips whatever came while it was busy, so a slow viewer
//! never holds back Chrome or another viewer, and each holds at most one
//! frame.

use std::{sync::Arc, time::Duration};

use bruhs_models::{
    crew::{LIVE_VIEW_ENDED, MAX_VIEWERS, MIN_FRAME_MS, SCREENCAST_QUALITY, VIEWERS_FULL},
    local_tools::{ComputerState, Viewport, COMPUTER_VIEWPORT},
    num::ToIntSaturating,
};
use serde_json::{json, Value};
use tokio::{sync::watch, time::Instant};

use super::{browser::Cdp, ProcessPolicy, ToolError};

/// How long an unwatched screencast keeps its connection, so a viewer that
/// comes straight back doesn't reconnect.
const UNWATCHED_END: Duration = Duration::from_secs(30);
/// How long a screencast that lost its page waits before connecting again,
/// while it is still watched.
const RECONNECT_AFTER: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Latest {
    /// Bumped with each frame.
    sequence: u64,
    frame: Option<Arc<[u8]>>,
    ended: bool,
}

/// The newest frame of one bruh's browser and who watches it.
pub(super) struct ScreencastHub {
    /// The largest frame passed on, in bytes.
    budget: usize,
    latest: watch::Sender<Latest>,
    viewers: watch::Sender<usize>,
}

impl ScreencastHub {
    pub(super) fn new(budget: usize) -> Arc<Self> {
        Arc::new(Self {
            budget,
            latest: watch::channel(Latest::default()).0,
            viewers: watch::channel(0).0,
        })
    }

    /// Make `frame` the newest. A frame over the budget is dropped.
    pub(super) fn publish(&self, frame: Vec<u8>) {
        if frame.len() > self.budget {
            tracing::debug!(bytes = frame.len(), "dropped a live view frame over budget");
            return;
        }
        let frame: Arc<[u8]> = frame.into();
        self.latest.send_if_modified(|latest| {
            if latest.ended {
                return false;
            }
            latest.sequence = latest.sequence.wrapping_add(1);
            latest.frame = Some(frame);
            true
        });
    }

    /// A new viewer, which starts at the newest frame. At most
    /// [`MAX_VIEWERS`] at once.
    pub(super) fn viewer(self: &Arc<Self>) -> Result<Viewer, ToolError> {
        if self.latest.borrow().ended {
            return Err(ToolError::NotFound(LIVE_VIEW_ENDED.into()));
        }
        let mut admitted = false;
        self.viewers.send_if_modified(|count| {
            admitted = *count < MAX_VIEWERS;
            if admitted {
                *count = count.saturating_add(1);
            }
            admitted
        });
        if !admitted {
            return Err(ToolError::Refused(VIEWERS_FULL.into()));
        }
        Ok(Viewer {
            hub: Arc::clone(self),
            latest: self.latest.subscribe(),
            taken: 0,
            unacked: false,
        })
    }

    pub(super) fn watched(&self) -> bool {
        *self.viewers.borrow() > 0
    }

    /// The viewer count as it changes, which starts and stops the screencast.
    pub(super) fn watching(&self) -> watch::Receiver<usize> {
        self.viewers.subscribe()
    }

    /// No frame comes any more: every viewer's next frame is `None`.
    pub(super) fn end(&self) {
        self.latest.send_modify(|latest| {
            latest.ended = true;
            latest.frame = None;
        });
    }
}

/// One live view of a bruh's browser. Dropping it leaves.
pub struct Viewer {
    hub: Arc<ScreencastHub>,
    latest: watch::Receiver<Latest>,
    /// The sequence of the last frame this viewer took.
    taken: u64,
    unacked: bool,
}

impl Viewer {
    /// The newest frame this viewer hasn't had. Waits while the last one is
    /// unacked or nothing is new. `None` once the live view has ended.
    /// Cancel safe: a frame is taken only as it is returned.
    pub async fn next_frame(&mut self) -> Option<Arc<[u8]>> {
        loop {
            let frame = {
                let latest = self.latest.borrow_and_update();
                if latest.ended {
                    return None;
                }
                let fresh = !self.unacked && latest.sequence != self.taken;
                match &latest.frame {
                    Some(frame) if fresh => Some((latest.sequence, Arc::clone(frame))),
                    _ => None,
                }
            };
            if let Some((sequence, frame)) = frame {
                self.taken = sequence;
                self.unacked = true;
                return Some(frame);
            }
            if self.latest.changed().await.is_err() {
                return None;
            }
        }
    }

    /// The viewer has shown its frame and can take the next.
    pub fn ack(&mut self) {
        self.unacked = false;
    }
}

impl std::fmt::Debug for Viewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Viewer")
            .field("taken", &self.taken)
            .field("unacked", &self.unacked)
            .finish_non_exhaustive()
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.hub
            .viewers
            .send_modify(|count| *count = count.saturating_sub(1));
    }
}

/// A live view of a bruh's browser: its frames and its state as they change.
pub struct ComputerWatch {
    pub agent_id: String,
    pub viewer: Viewer,
    pub state: watch::Receiver<ComputerState>,
}

/// An open page's screencast, run whenever someone watches. Dropping it
/// stops the screencast and its connection.
pub(super) struct ScreencastTask(tokio::task::JoinHandle<()>);

impl ScreencastTask {
    /// Follow the page at `socket_url` for as long as it is open: connect
    /// while watched, and again if the connection drops while watched.
    pub(super) fn start(
        socket_url: String,
        hub: Arc<ScreencastHub>,
        state: watch::Sender<ComputerState>,
        policy: ProcessPolicy,
    ) -> Self {
        Self(tokio::spawn(async move {
            let mut watching = hub.watching();
            loop {
                if watching.wait_for(|count| *count > 0).await.is_err() {
                    return;
                }
                run_screencast(socket_url.clone(), Arc::clone(&hub), state.clone(), policy).await;
                if hub.watched() {
                    tokio::time::sleep(RECONNECT_AFTER).await;
                }
            }
        }))
    }
}

impl Drop for ScreencastTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// One CDP connection to a page target: its screencast while watched, its
/// main-frame address, and while headed its size from the frames. Ends
/// when the page closes or nobody has watched for [`UNWATCHED_END`].
pub(super) async fn run_screencast(
    socket_url: String,
    hub: Arc<ScreencastHub>,
    state: watch::Sender<ComputerState>,
    policy: ProcessPolicy,
) {
    let result = async {
        let mut cdp = Cdp::connect(&socket_url, policy).await?;
        stream(&mut cdp, &hub, &state).await
    }
    .await;
    if let Err(error) = result {
        tracing::debug!(%error, "live view connection ended");
    }
}

/// The screencast's read loop. Every message is read here and replies are
/// matched by id, so no frame or navigation is lost to a waiting call.
async fn stream(
    cdp: &mut Cdp,
    hub: &ScreencastHub,
    state: &watch::Sender<ComputerState>,
) -> Result<(), ToolError> {
    let mut requests = Requests::default();
    requests.sent(cdp.send("Page.enable", json!({})).await?, "Page.enable");
    let mut watching = hub.watching();
    let mut streaming = false;
    let mut unwatched_since = Some(Instant::now());
    // The frame Chrome waits on, by its session id.
    let mut unacked: Option<Value> = None;
    let mut last_ack: Option<Instant> = None;
    let mut main_frame: Option<String> = None;
    let gap = Duration::from_millis(MIN_FRAME_MS);
    loop {
        let watched = *watching.borrow_and_update() > 0;
        if watched != streaming {
            streaming = watched;
            if watched {
                let start = json!({
                    "format": "jpeg",
                    "quality": SCREENCAST_QUALITY,
                    "maxWidth": COMPUTER_VIEWPORT.width,
                    "maxHeight": COMPUTER_VIEWPORT.height,
                });
                let id = cdp.send("Page.startScreencast", start).await?;
                requests.sent(id, "Page.startScreencast");
                unwatched_since = None;
            } else {
                let id = cdp.send("Page.stopScreencast", json!({})).await?;
                requests.sent(id, "Page.stopScreencast");
                unacked = None;
                unwatched_since = Some(Instant::now());
            }
        }
        let now = Instant::now();
        let ack_at = last_ack.map_or(now, |at| (at + gap).max(now));
        let end_at = unwatched_since.map_or(now, |since| since + UNWATCHED_END);
        tokio::select! {
            changed = watching.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
            }
            message = cdp.next_message() => {
                let message = message?;
                match message["method"].as_str() {
                    Some("Page.screencastFrame") if streaming => {
                        let params = &message["params"];
                        show_frame(hub, state, params);
                        unacked = Some(params["sessionId"].clone());
                    }
                    Some("Page.frameNavigated") => {
                        let frame = &message["params"]["frame"];
                        if frame["parentId"].is_null() {
                            main_frame = frame["id"].as_str().map(str::to_owned);
                            follow(state, frame["url"].as_str());
                        }
                    }
                    Some("Page.navigatedWithinDocument") => {
                        let params = &message["params"];
                        if main_frame.is_some() && params["frameId"].as_str() == main_frame.as_deref() {
                            follow(state, params["url"].as_str());
                        }
                    }
                    Some(_) => {}
                    None => requests.answered(&message),
                }
            }
            () = tokio::time::sleep_until(ack_at), if unacked.is_some() => {
                if let Some(session) = unacked.take() {
                    let id = cdp
                        .send("Page.screencastFrameAck", json!({"sessionId": session}))
                        .await?;
                    requests.sent(id, "Page.screencastFrameAck");
                    last_ack = Some(Instant::now());
                }
            }
            () = tokio::time::sleep_until(end_at), if unwatched_since.is_some() => return Ok(()),
        }
    }
}

/// Publish a screencast frame, and while headed take the view's size from
/// it: the window may have been resized since it was measured.
fn show_frame(hub: &ScreencastHub, state: &watch::Sender<ComputerState>, params: &Value) {
    let frame = params["data"]
        .as_str()
        .map(|data| bruhs_models::base64::STANDARD.decode(data));
    match frame {
        Some(Ok(frame)) if !frame.is_empty() => hub.publish(frame),
        _ => tracing::debug!("Chrome sent an unreadable live view frame"),
    }
    let side = |name: &str| {
        params["metadata"][name]
            .as_f64()
            .map(|px| px.round().to_u32_saturating())
            .filter(|px| *px > 0)
    };
    if let (Some(width), Some(height)) = (side("deviceWidth"), side("deviceHeight")) {
        let size = Viewport { width, height };
        state.send_if_modified(|state| {
            let resized = state.headed && state.viewport != size;
            if resized {
                state.viewport = size;
            }
            resized
        });
    }
}

/// The page's main frame is now at `url`.
fn follow(state: &watch::Sender<ComputerState>, url: Option<&str>) {
    let Some(url) = url else {
        return;
    };
    state.send_if_modified(|state| {
        let moved = state.url.as_deref() != Some(url);
        if moved {
            state.url = Some(url.to_owned());
        }
        moved
    });
}

/// The screencast's own commands awaiting replies, so a refusal is logged
/// under its name. Bounded by the commands in flight.
#[derive(Default)]
struct Requests(Vec<(u64, &'static str)>);

impl Requests {
    fn sent(&mut self, id: u64, method: &'static str) {
        self.0.push((id, method));
    }

    fn answered(&mut self, reply: &Value) {
        let Some(id) = reply["id"].as_u64() else {
            return;
        };
        if let Some(index) = self.0.iter().position(|(sent, _)| *sent == id) {
            let (_, method) = self.0.swap_remove(index);
            if let Some(error) = reply.get("error") {
                tracing::warn!(%method, %error, "Chrome refused a live view command");
            }
        }
    }
}

#[cfg(test)]
pub(super) mod fake_chrome;

#[cfg(test)]
mod tests;
