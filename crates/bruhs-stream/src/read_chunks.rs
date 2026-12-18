//! A reader's bytes as a stream of chunks, for streaming HTTP bodies.

use crate::{generate, Generator};
use bytes::Bytes;
use std::future::Future;
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt as _};

/// Reads `reader` to its end as a stream of [`Bytes`] chunks.
///
/// This is `tokio_util::io::ReaderStream::with_capacity`, which it replaced,
/// chunk for chunk:
///
/// - Each poll makes one read into the unused part of a `capacity`-byte
///   buffer and yields what that read returned. A short read leaves the
///   rest of the buffer for the next read, so the following chunk is at most
///   that big; once the buffer is used up, a fresh one of `capacity` bytes
///   starts.
/// - A read of 0 bytes ends the stream.
/// - A read error is yielded once, then the stream ends.
/// - Nothing is read until the stream is polled, and dropping it drops the
///   reader.
///
/// # Panics
///
/// When `capacity` is 0.
pub fn read_chunks<R>(
    mut reader: R,
    capacity: usize,
) -> Generator<io::Result<Bytes>, impl Future<Output = ()>>
where
    R: AsyncRead + Unpin,
{
    assert!(capacity > 0, "read_chunks needs a nonzero capacity");
    generate(move |out| async move {
        let mut room = capacity;
        loop {
            let mut chunk = Vec::with_capacity(room);
            match reader.read_buf(&mut chunk).await {
                Ok(0) => return,
                Ok(read) => {
                    room -= read;
                    if room == 0 {
                        room = capacity;
                    }
                    out.emit(Ok(Bytes::from(chunk))).await;
                }
                Err(error) => {
                    out.emit(Err(error)).await;
                    return;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests;
