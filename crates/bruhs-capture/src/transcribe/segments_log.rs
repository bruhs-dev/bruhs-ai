//! JSONL log of `TranscriptSegment`s alongside each meeting's WAV file.
//! One JSON object per line, terminated by `\n`. We use append-only
//! semantics so partial transcripts survive crashes.

use bruhs_models::TranscriptSegment;
use std::io::{Read, Write};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("serde: {0}")]
    Serde(#[from] serde_json::Error),
}

pub fn append_segment(jsonl_path: &Path, segment: &TranscriptSegment) -> Result<(), LogError> {
    let mut file = crate::paths::append_private_file(jsonl_path)?;
    let line = serde_json::to_string(segment)?;
    file.write_all(line.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(())
}

// Tolerant manual salvage only: synchronization and automatic finalization must
// use the strict reader so corruption cannot silently shrink a transcript.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "kept for manual salvage; only tests call it today"
    )
)]
pub fn load_segments(jsonl_path: &Path) -> Result<Vec<TranscriptSegment>, LogError> {
    if !jsonl_path.exists() {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(jsonl_path)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| LogError::Io(std::io::Error::other(format!("non-utf8 jsonl: {e}"))))?;
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<TranscriptSegment>(line) {
            Ok(seg) => out.push(seg),
            Err(e) => {
                tracing::warn!("skipping malformed jsonl line {idx}: {e}");
            }
        }
    }
    Ok(out)
}

/// Strict, bounded read for synchronization. A damaged line is not a smaller
/// successful transcript; tolerant recovery remains available via `load_segments`.
pub fn load_snapshot(jsonl_path: &Path) -> Result<Vec<TranscriptSegment>, LogError> {
    let file = match std::fs::File::open(jsonl_path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    const LIMIT: u64 = 64 * 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(std::io::Error::other("Transcript exceeds snapshot limit").into());
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| std::io::Error::other("Transcript is not UTF-8"))?;
    let mut segments = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if segments.len() == 100_000 {
            return Err(std::io::Error::other("Transcript exceeds record limit").into());
        }
        segments.push(serde_json::from_str(line)?);
    }
    Ok(segments)
}

/// Replace the jsonl file with `segments`, one per line. Used by
/// diarize to write speaker_id back after transcription completes.
pub fn write_all(jsonl_path: &Path, segments: &[TranscriptSegment]) -> Result<(), LogError> {
    // Post-diarization failure must not truncate the only complete transcript.
    let parent = jsonl_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = bruhs_os::temp::NamedTempFile::new_in(parent)?;
    let mut w = std::io::BufWriter::new(temporary.as_file_mut());
    for seg in segments {
        if !seg.confidence.is_finite()
            || seg
                .speaker_confidence
                .is_some_and(|value| !value.is_finite())
        {
            return Err(std::io::Error::other("Transcript contains invalid confidence").into());
        }
        let line = serde_json::to_string(seg).map_err(LogError::from)?;
        writeln!(w, "{line}")?;
    }
    w.flush()?;
    drop(w);
    temporary.as_file().sync_all()?;
    temporary
        .persist(jsonl_path)
        .map_err(|error| LogError::Io(error.error))?;
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests;
