//! Bounded newline framing; rejected input never becomes a partial command.
use std::io;
use tokio::io::{AsyncBufRead, AsyncBufReadExt};

/// Includes the newline, when present. The private bridge has its own limit.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;

pub enum Frame<'a> {
    Message(&'a [u8]),
    Oversized,
}

pub struct StdioInput<R> {
    reader: R,
    buffer: Vec<u8>,
    discarding: bool,
    yielded: bool,
}

impl<R: AsyncBufRead + Unpin> StdioInput<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            buffer: Vec::with_capacity(MAX_REQUEST_BYTES),
            discarding: false,
            yielded: false,
        }
    }

    pub async fn next(&mut self) -> io::Result<Option<Frame<'_>>> {
        // A pending read may lose a select race with a workspace response.
        // Keep partial bytes until we actually return the complete frame.
        if self.yielded {
            self.buffer.clear();
            self.yielded = false;
        }
        loop {
            let chunk = self.reader.fill_buf().await?;
            if chunk.is_empty() {
                self.yielded = true;
                return Ok((!self.buffer.is_empty()).then_some(Frame::Message(&self.buffer)));
            }
            let newline = chunk.iter().position(|byte| *byte == b'\n');
            let consumed = newline.map_or(chunk.len(), |index| index + 1);
            if self.discarding {
                self.reader.consume(consumed);
                self.discarding = newline.is_none();
                continue;
            }
            if consumed > MAX_REQUEST_BYTES - self.buffer.len() {
                self.reader.consume(consumed);
                self.discarding = newline.is_none();
                self.buffer.clear();
                // Respond immediately even if a client has not sent a newline.
                // The next call drains this frame before accepting another one.
                return Ok(Some(Frame::Oversized));
            }
            self.buffer.extend_from_slice(&chunk[..consumed]);
            self.reader.consume(consumed);
            if newline.is_some() {
                self.yielded = true;
                return Ok(Some(Frame::Message(&self.buffer)));
            }
        }
    }
}

#[cfg(test)]
mod tests;
