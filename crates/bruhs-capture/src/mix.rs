//! Mix mic + system audio WAVs into a single mixed file for
//! transcription. Both inputs are 16-bit PCM (multi-channel input is
//! downmixed). Sample rates may differ (mic from cpal at device-native rate,
//! sys from SCK at 48kHz); sys is resampled to mic's rate via rubato.
//!
//! Both inputs are streamed in chunks, so memory stays bounded however long
//! the meeting was. The output is written to a temporary file and renamed into
//! place only when complete.

use crate::resample::{MonoResampler, ResampleError};
use bruhs_models::logic::wav::{
    resampled_len, SampleFormat, WavError, WavIntoSamples, WavSpec, WavWriter,
};
use bruhs_models::num::{clamp_to_i16, ToIntSaturating};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum MixError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("wav: {0}")]
    Hound(#[from] WavError),
    #[error("unsupported format: {0:?}")]
    UnsupportedFormat(WavSpec),
    #[error("resample: {0}")]
    Resample(#[from] ResampleError),
}

/// Mix two WAVs into one mono WAV at the mic's rate. When only the microphone
/// was recorded, copy `mic_path` to `out_path`.
pub fn mix(mic_path: &Path, sys_path: Option<&Path>, out_path: &Path) -> Result<(), MixError> {
    let mic = MonoFrames::open(mic_path)?;
    let Some(sys_path) = sys_path else {
        // Mic-only — passthrough.
        drop(mic);
        let mut source = File::open(mic_path)?;
        let mut target = crate::paths::create_private_file(out_path)?;
        std::io::copy(&mut source, &mut target)?;
        target.sync_all()?;
        return Ok(());
    };
    let sys = MonoFrames::open(sys_path)?;
    let mic_spec = mic.spec;
    let sys: Box<dyn Iterator<Item = Result<i16, MixError>>> =
        if sys.spec.sample_rate == mic_spec.sample_rate {
            Box::new(sys)
        } else {
            Box::new(Resampled::new(sys, mic_spec.sample_rate)?)
        };
    write_mixed(mic, sys, mic_spec, out_path)
}

/// Equal-weight sum with clipping, until both inputs are exhausted.
fn write_mixed(
    mut mic: impl Iterator<Item = Result<i16, MixError>>,
    mut sys: impl Iterator<Item = Result<i16, MixError>>,
    spec: WavSpec,
    out_path: &Path,
) -> Result<(), MixError> {
    let parent = out_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    // Created 0600; an error before `persist` removes the partial file.
    let mut temporary = bruhs_os::temp::NamedTempFile::new_in(parent)?;
    {
        let file = std::io::BufWriter::new(temporary.as_file_mut());
        let mut writer = WavWriter::new(file, spec)?;
        loop {
            let (m, s) = (mic.next().transpose()?, sys.next().transpose()?);
            if m.is_none() && s.is_none() {
                break;
            }
            let sum = i32::from(m.unwrap_or(0)) + i32::from(s.unwrap_or(0));
            writer.write_sample(clamp_to_i16(sum))?;
        }
        writer.finalize()?;
    }
    temporary.as_file().sync_all()?;
    temporary
        .persist(out_path)
        .map_err(|error| MixError::Io(error.error))?;
    Ok(())
}

/// A 16-bit PCM WAV read one mono frame at a time (channels averaged).
struct MonoFrames {
    spec: WavSpec,
    /// Mono frames in the file (a trailing partial frame counts as one).
    frames: usize,
    channels: usize,
    samples: WavIntoSamples<BufReader<File>, i16>,
}

impl MonoFrames {
    fn open(path: &Path) -> Result<Self, MixError> {
        let reader = crate::wav_file::open(path)?;
        let spec = reader.spec();
        if spec.bits_per_sample != 16 || spec.sample_format != SampleFormat::Int {
            return Err(MixError::UnsupportedFormat(spec));
        }
        let channels = usize::from(spec.channels.max(1));
        Ok(Self {
            spec: WavSpec {
                channels: 1,
                ..spec
            },
            frames: (reader.len() as usize).div_ceil(channels),
            channels,
            samples: reader.into_samples(),
        })
    }
}

impl Iterator for MonoFrames {
    type Item = Result<i16, MixError>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut sum = 0i32;
        let mut count = 0i32;
        for _ in 0..self.channels {
            match self.samples.next() {
                Some(Ok(sample)) => {
                    sum += i32::from(sample);
                    count += 1;
                }
                Some(Err(error)) => return Some(Err(error.into())),
                None => break,
            }
        }
        (count > 0).then(|| Ok(clamp_to_i16(sum / count)))
    }
}

/// Resample mono PCM with bounded memory, one chunk at a time.
struct Resampled {
    input: MonoFrames,
    resampler: MonoResampler,
    chunk: Vec<f32>,
    output: Vec<i16>,
    position: usize,
    /// Output samples still to produce (input frames × to / from).
    remaining: usize,
}

impl Resampled {
    fn new(input: MonoFrames, to_rate: u32) -> Result<Self, MixError> {
        let from_rate = input.spec.sample_rate;
        let resampler = MonoResampler::new(input.frames, from_rate, to_rate)?;
        let remaining = resampled_len(input.frames, from_rate, to_rate);
        Ok(Self {
            input,
            chunk: Vec::with_capacity(resampler.chunk_size()),
            resampler,
            output: Vec::new(),
            position: 0,
            remaining,
        })
    }

    /// Resample the next input chunk. `false` when the input is exhausted.
    fn refill(&mut self) -> Result<bool, MixError> {
        self.chunk.clear();
        for sample in self.input.by_ref().take(self.resampler.chunk_size()) {
            self.chunk.push(f32::from(sample?) / f32::from(i16::MAX));
        }
        if self.chunk.is_empty() {
            return Ok(false);
        }
        let resampled = self.resampler.process(&self.chunk)?;
        self.output.clear();
        self.output
            .extend(resampled.iter().map(|&sample| to_pcm(sample)));
        self.position = 0;
        Ok(true)
    }
}

fn to_pcm(sample: f32) -> i16 {
    (sample * f32::from(i16::MAX)).to_i16_saturating()
}

impl Iterator for Resampled {
    type Item = Result<i16, MixError>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.remaining > 0 {
            if let Some(&sample) = self.output.get(self.position) {
                self.position += 1;
                self.remaining -= 1;
                return Some(Ok(sample));
            }
            match self.refill() {
                Ok(true) => {}
                Ok(false) => return None,
                Err(error) => {
                    self.remaining = 0;
                    return Some(Err(error));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
