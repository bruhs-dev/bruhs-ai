//! One reconnecting daemon subscription, polled independently of server events.
use bruhs_core::capture_client::DaemonEndpoint;
use futures_core::Stream;
use futures_util::StreamExt;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct RetryPolicy {
    pub initial: Duration,
    pub maximum: Duration,
    pub headers_timeout: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            maximum: Duration::from_secs(30),
            headers_timeout: Duration::from_secs(3),
        }
    }
}

// A broken upstream must not grow an unterminated frame without limit.
const MAX_BUFFER_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn events(daemon: DaemonEndpoint, retry: RetryPolicy) -> impl Stream<Item = String> {
    bruhs_stream::generate(|out| async move {
        let url = match daemon.url(&["events"]) {
            Ok(url) => url,
            Err(error) => {
                tracing::warn!("capture stream unavailable: {error}");
                return;
            }
        };
        let client = match bruhs_core::http_client::builder()
            .timeout(Duration::from_secs(60 * 60))
            .build()
        {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!("capture stream client unavailable: {error}");
                return;
            }
        };
        let mut delay = retry.initial;
        loop {
            // The token is re-read per attempt: a restarted daemon has a new one.
            let request = daemon.authorize(client.get(url.clone())).await;
            let response = tokio::time::timeout(retry.headers_timeout, request.send()).await;
            if let Ok(Ok(response)) = response {
                if response.status().is_success() {
                    // Downstream connections stay open while upstream reconnects.
                    // Tell them to reconcile the disconnected interval as well.
                    out.emit(r#"{"kind":"stream_opened"}"#.to_string()).await;
                    let mut bytes = response.bytes_stream();
                    let mut frames = FrameBuffer::default();
                    while let Some(Ok(chunk)) = bytes.next().await {
                        if frames.len().saturating_add(chunk.len()) > MAX_BUFFER_BYTES {
                            tracing::warn!("capture stream exceeded the frame buffer limit");
                            break;
                        }
                        frames.push(&chunk);
                        while let Some(frame) = frames.next_frame() {
                            if let Some(payload) = parse_sse_data(frame) {
                                delay = retry.initial;
                                out.emit(payload).await;
                            }
                        }
                    }
                }
            }
            // Dropping a subscriber cancels this timer/request; no detached retry task.
            tokio::time::sleep(delay).await;
            delay = delay.saturating_mul(2).min(retry.maximum);
        }
    })
}

/// Bytes of an SSE response split into frames at blank lines (`\n\n` or
/// `\r\n\r\n`). Remembers how far it has looked, so a frame arriving in
/// many small chunks is scanned once, not once per chunk.
#[derive(Default)]
struct FrameBuffer {
    buffer: Vec<u8>,
    consumed: usize,
    /// Bytes before this offset hold no frame end.
    scanned: usize,
}

impl FrameBuffer {
    fn len(&self) -> usize {
        self.buffer.len() - self.consumed
    }

    fn push(&mut self, chunk: &[u8]) {
        // Move an incomplete tail once per chunk, rather than after every frame.
        if self.consumed != 0 {
            self.buffer.drain(..self.consumed);
            self.scanned -= self.consumed;
            self.consumed = 0;
        }
        self.buffer.extend_from_slice(chunk);
    }

    /// The next complete frame, including its terminator.
    fn next_frame(&mut self) -> Option<&[u8]> {
        let remaining = &self.buffer[self.consumed..];
        let from = self.scanned - self.consumed;
        match frame_end(remaining, from) {
            Some(end) => {
                let start = self.consumed;
                self.consumed += end;
                self.scanned = self.consumed;
                Some(&self.buffer[start..self.consumed])
            }
            None => {
                self.scanned = self.buffer.len();
                None
            }
        }
    }
}

/// Scan new bytes, checking a terminator only when its final LF arrives.
fn frame_end(buffer: &[u8], from: usize) -> Option<usize> {
    buffer
        .get(from..)?
        .iter()
        .enumerate()
        .find_map(|(i, &byte)| {
            if byte != b'\n' {
                return None;
            }
            let end = from + i + 1;
            let prefix = &buffer[..end];
            (prefix.ends_with(b"\n\n") || prefix.ends_with(b"\r\n\r\n")).then_some(end)
        })
}

fn parse_sse_data(frame: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(frame).ok()?;
    let mut lines = text
        .lines()
        .filter_map(|line| {
            line.strip_prefix("data:")
                .map(|data| data.strip_prefix(' ').unwrap_or(data))
        })
        .peekable();
    lines.peek()?;
    Some(lines.collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod performance;
