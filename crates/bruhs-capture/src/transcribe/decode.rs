//! Convert a recorded WAV file into Whisper's expected input: f32
//! samples, mono, 16 kHz. We do all of: read i16 PCM via the shared WAV decoder, mix to
//! mono, resample to 16 kHz with the capture resampler.

use crate::resample::{resample_mono, ResampleError};
use bruhs_models::logic::wav::{self, WavError};
use bruhs_models::num::ToFloatLossy;
use std::path::Path;

const TARGET_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("wav: {0}")]
    Hound(#[from] WavError),
    #[error("resample: {0}")]
    Resample(#[from] ResampleError),
    #[error("unsupported wav format: {0}")]
    UnsupportedFormat(String),
}

/// Decode a WAV file starting from `mono_sample_offset` (post-mix-to-mono
/// sample index). Returns the decoded 16 kHz f32 samples from that point
/// onward, plus the new offset (old offset + samples read) for the caller to
/// persist as the next watermark.
///
/// This avoids re-reading the entire file on every tick — only the new audio
/// since the last decode is processed.
///
/// Returns `(new_samples, new_mono_offset)`. On error, returns `Err`.
pub fn decode_wav_from_sample(
    path: &Path,
    mono_sample_offset: u32,
) -> Result<(Vec<f32>, u32), DecodeError> {
    let mut reader = crate::wav_file::open(path)?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != wav::SampleFormat::Int {
        return Err(DecodeError::UnsupportedFormat(format!(
            "expected 16-bit PCM, got {} bits {:?}",
            spec.bits_per_sample, spec.sample_format
        )));
    }
    let channels = spec.channels as usize;
    if channels == 0 {
        return Err(DecodeError::UnsupportedFormat("0 channels".into()));
    }

    // mono_sample_offset is in post-mix mono samples; each mono sample
    // corresponds to `channels` raw interleaved PCM samples.
    let raw_sample_offset =
        mono_sample_offset.saturating_mul(u32::try_from(channels).unwrap_or(u32::MAX));
    // Seek past already-processed samples. WavReader::seek takes a sample offset
    // in units of single-channel samples (i.e. interleaved frames × channels).
    reader.seek(raw_sample_offset)?;

    // Read the remaining interleaved samples and mix to mono f32.
    // channels > 0 is guaranteed by the UnsupportedFormat check above.
    let remaining_cap = (reader.len().saturating_sub(raw_sample_offset) as usize) / channels;
    let mut mono: Vec<f32> = Vec::with_capacity(remaining_cap);
    let mut chan_buf = vec![0i32; channels];
    let mut chan_idx = 0usize;
    for sample in reader.samples::<i16>() {
        let s = sample?;
        chan_buf[chan_idx] = i32::from(s);
        chan_idx += 1;
        if chan_idx == channels {
            let sum: i32 = chan_buf.iter().copied().sum();
            let avg = sum.to_f32_lossy() / channels.to_f32_lossy() / f32::from(i16::MAX);
            mono.push(avg);
            chan_idx = 0;
        }
    }

    let new_offset =
        mono_sample_offset.saturating_add(u32::try_from(mono.len()).unwrap_or(u32::MAX));

    if spec.sample_rate == TARGET_SAMPLE_RATE {
        return Ok((mono, new_offset));
    }
    let resampled = resample_mono(&mono, spec.sample_rate, TARGET_SAMPLE_RATE)?;
    // The new offset is still in source-rate mono samples (not resampled),
    // because the caller tracks source-rate watermarks.
    Ok((resampled, new_offset))
}

/// Load a WAV file, mix to mono, and resample to 16 kHz f32. Returns the
/// final mono sample buffer.
pub fn decode_wav_to_whisper_input(path: &Path) -> Result<Vec<f32>, DecodeError> {
    let mut reader = crate::wav_file::open(path)?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != wav::SampleFormat::Int {
        return Err(DecodeError::UnsupportedFormat(format!(
            "expected 16-bit PCM, got {} bits {:?}",
            spec.bits_per_sample, spec.sample_format
        )));
    }
    let channels = spec.channels as usize;
    if channels == 0 {
        return Err(DecodeError::UnsupportedFormat("0 channels".into()));
    }

    // Read interleaved samples and average across channels into f32 mono.
    // channels > 0 is guaranteed by the UnsupportedFormat check above.
    let mut mono: Vec<f32> = Vec::with_capacity(reader.len() as usize / channels);
    let mut chan_buf = vec![0i32; channels];
    let mut chan_idx = 0usize;
    for sample in reader.samples::<i16>() {
        let s = sample?;
        chan_buf[chan_idx] = i32::from(s);
        chan_idx += 1;
        if chan_idx == channels {
            let sum: i32 = chan_buf.iter().copied().sum();
            let avg = sum.to_f32_lossy() / channels.to_f32_lossy() / f32::from(i16::MAX);
            mono.push(avg);
            chan_idx = 0;
        }
    }

    if spec.sample_rate == TARGET_SAMPLE_RATE {
        return Ok(mono);
    }
    Ok(resample_mono(&mono, spec.sample_rate, TARGET_SAMPLE_RATE)?)
}

#[cfg(test)]
#[path = "decode/tests.rs"]
mod tests;
