//! Bounded, non-overlapping local preview chunks. The final pass uses the full recording.
use super::*;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Instant;
use tokio::sync::{mpsc, watch};

pub(super) fn record(
    buffer: &Mutex<Vec<f32>>,
    rate: u32,
    stop: Receiver<bool>,
    limit: Duration,
    chunks: mpsc::Sender<Vec<u8>>,
) -> bool {
    let start = Instant::now();
    let mut offset = 0usize;
    loop {
        let remaining = limit.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return true;
        }
        match stop.recv_timeout(remaining.min(Duration::from_millis(200))) {
            Ok(save) => return save,
            Err(RecvTimeoutError::Disconnected) => return false,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // Schema permits a single queued chunk and a single decoder. Audio stays
        // in the original buffer until capacity returns, including on slower hosts.
        if let Ok(slot) = chunks.try_reserve() {
            let frames = buffer.lock().ok().and_then(|pcm| {
                let pending = pcm.get(offset..)?;
                let count = chunk_end(pending, rate as usize)?;
                Some(pending[..count].to_vec())
            });
            if let Some(frames) = frames {
                if let Ok(wav) = encode_wav_16bit_mono(&frames, rate) {
                    offset += frames.len();
                    slot.send(wav);
                }
            }
        }
    }
}

fn chunk_end(pcm: &[f32], rate: usize) -> Option<usize> {
    if rate == 0 || pcm.len() < rate * 2 {
        return None;
    }
    let max = (rate * 8).min(pcm.len());
    // Prefer the latest quiet 200 ms after two seconds; force a boundary for
    // continuous speech. Only the final transcription is inserted into the draft.
    let width = (rate / 5).max(1);
    if let Some((i, _)) = pcm[..max]
        .chunks_exact(width)
        .enumerate()
        .rev()
        .take_while(|(i, _)| (i + 1) * width >= rate * 2)
        .find(|(_, chunk)| chunk.iter().all(|s| s.abs() < 0.005))
    {
        return Some((i + 1) * width);
    }
    (max == rate * 8).then_some(max)
}

pub async fn transcribe(
    mut chunks: mpsc::Receiver<Vec<u8>>,
    options: bruhs_models::local_tools::DictationOptions,
    updates: watch::Sender<String>,
) {
    let mut preview = String::new();
    while let Some(wav) = chunks.recv().await {
        if chunks.is_closed() || updates.is_closed() {
            break;
        }
        let Ok(reply) = bruhs_core::capture_client::transcribe_dictation(
            bruhs_core::capture_client::endpoint(),
            &options,
            wav,
        )
        .await
        else {
            continue;
        };
        let words = reply.text.trim();
        if !words.is_empty() {
            if !preview.is_empty() {
                preview.push(' ');
            }
            preview.push_str(words);
            updates.send_replace(preview.clone());
        }
    }
}
#[cfg(test)]
mod tests;
