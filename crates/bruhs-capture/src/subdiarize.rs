//! Sub-speaker diarization for the "them" channel.
//!
//! After the me/them split in `diarize.rs`, this module refines the "them"
//! segments into numbered sub-speakers (them_1, them_2, ...) using:
//!
//! 1. sherpa-onnx's 3D-Speaker model (via `bruhs-sherpa`) to extract a
//!    per-segment embedding.
//! 2. L2-normalized embeddings so cosine similarity == dot product.
//! 3. Simple k-means (Lloyd's, 10 restarts, seed 42) with cosine distance.
//! 4. Silhouette score to auto-select k from 1..=max_speakers.
//! 5. Clusters labeled by first-appearance order so labels are deterministic.
//!
//! "me" segments pass through unchanged.

use crate::resample::ResampleError;
#[cfg(target_os = "macos")]
use bruhs_models::logic::wav::SampleFormat;
use bruhs_models::logic::wav::WavError;
use bruhs_models::num::ToFloatLossy;
use bruhs_models::{ClusterCentroid, SpeakerId, TranscriptSegment};
use bruhs_random::seeded::StdRng;
use std::collections::HashMap;
use std::path::Path;

use bruhs_models::OcrObservation;

// The speaker model was trained at 16 kHz.
#[cfg(target_os = "macos")]
const TARGET_SAMPLE_RATE: u32 = 16_000;
// Segments shorter than this (ms) produce very noisy embeddings; we still
// embed them but accept that clustering will absorb them into a neighbour.
#[cfg(target_os = "macos")]
const MIN_SEGMENT_MS: u32 = 250;
// K-means: number of random restarts. Best-inertia restart is kept.
const KMEANS_RESTARTS: usize = 10;
// K-means: fixed seed for reproducibility across runs.
const KMEANS_SEED: u64 = 42;
// K-means: maximum Lloyd iterations per restart.
const KMEANS_MAX_ITER: usize = 100;

// ─────────────────────────────────────────────────────────────────────────────
// Error type
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum SubdiarizeError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("wav: {0}")]
    Hound(#[from] WavError),
    #[error("resample: {0}")]
    Resample(#[from] ResampleError),
    #[error("sherpa: {0}")]
    Sherpa(String),
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Run sub-speaker diarization on the "them" portion of segments.
/// Rewrites `speaker_id` from `"them"` → `"them_1"`, `"them_2"`, … based on
/// embedding clusters. `"me"` segments are untouched.
///
/// Returns `(cluster_count, centroids)` where `centroids` contains one
/// L2-normalized centroid per cluster alongside its label and earliest
/// start_ms. Returns `Ok((0, vec![]))` if there are no "them" segments.
#[cfg(target_os = "macos")]
pub fn assign_subspeakers(
    segments: &mut [TranscriptSegment],
    sys_wav_path: &Path,
    speaker_model_path: &Path,
    max_speakers: usize,
) -> Result<(usize, Vec<ClusterCentroid>), SubdiarizeError> {
    // 1. Collect indices of "them" segments.
    let them_indices: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, s)| s.speaker_id.as_deref() == Some("them"))
        .map(|(i, _)| i)
        .collect();

    if them_indices.is_empty() {
        return Ok((0, Vec::new()));
    }

    // 2. Load sys.wav as 16-bit mono PCM, convert to f32, resample to 16 kHz.
    let mono_16k = load_wav_mono_16k(sys_wav_path)?;

    // 3. Load the speaker-embedding model.
    let config = bruhs_sherpa::ExtractorConfig::new(speaker_model_path);
    let mut extractor = bruhs_sherpa::EmbeddingExtractor::new(&config)
        .map_err(|e| SubdiarizeError::Sherpa(e.to_string()))?;

    // 4. Per-segment: slice samples → embed → L2-normalize.
    let mut embeddings: Vec<Vec<f32>> = Vec::with_capacity(them_indices.len());
    for &idx in &them_indices {
        let seg = &segments[idx];
        let start_ms = seg.start_ms;
        let end_ms = seg.end_ms;

        // Warn but don't skip very short segments — clustering absorbs them.
        if end_ms.saturating_sub(start_ms) < MIN_SEGMENT_MS {
            tracing::debug!(
                segment_id = %seg.id,
                duration_ms = end_ms.saturating_sub(start_ms),
                "segment below min duration; embedding may be noisy"
            );
        }

        let chunk = slice_samples(&mono_16k, start_ms, end_ms, TARGET_SAMPLE_RATE);
        let raw = extractor
            .embed(&chunk, TARGET_SAMPLE_RATE)
            .map_err(|e| SubdiarizeError::Sherpa(e.to_string()))?;
        embeddings.push(l2_normalize(&raw));
    }

    // 5. Pick best k in 1..=max_speakers by silhouette score.
    let k_max = max_speakers.max(1).min(embeddings.len());
    let best_k = choose_k(&embeddings, k_max);

    // 6. Final clustering at chosen k.
    let assignments = kmeans(&embeddings, best_k, KMEANS_SEED);

    // 7. Build first-appearance label map: cluster id → 1-based display index.
    let label_map = first_appearance_labels(&assignments, best_k);

    // 8. Rewrite speaker_id on segments via the typed SpeakerId constructor.
    for (local_i, &seg_idx) in them_indices.iter().enumerate() {
        let cluster = assignments[local_i];
        let label = label_map[cluster];
        segments[seg_idx].speaker_id =
            Some(SpeakerId::Cluster(u32::try_from(label).unwrap_or(u32::MAX)).to_raw());
    }

    // 9. Compute per-cluster centroids (L2-normalized mean of member embeddings)
    //    and earliest start_ms, in first-appearance label order.
    let centroids = build_centroids(
        &embeddings,
        &assignments,
        best_k,
        &label_map,
        &them_indices,
        segments,
    );

    // 10. Write per-segment cosine similarity to the assigned cluster's centroid.
    //     This gives the UI a confidence signal to show on uncertain segments.
    for (local_i, &seg_idx) in them_indices.iter().enumerate() {
        let cluster = assignments[local_i];
        let centroid = &centroids[label_map[cluster] - 1]; // label is 1-based, vec is 0-based
        let sim = cosine_similarity(&embeddings[local_i], &centroid.embedding);
        segments[seg_idx].speaker_confidence = Some(sim);
    }

    Ok((best_k, centroids))
}

/// Stub for non-macOS builds so the module still compiles.
#[cfg(not(target_os = "macos"))]
pub fn assign_subspeakers(
    _segments: &mut [TranscriptSegment],
    _sys_wav_path: &Path,
    _speaker_model_path: &Path,
    _max_speakers: usize,
) -> Result<(usize, Vec<ClusterCentroid>), SubdiarizeError> {
    Ok((0, Vec::new()))
}

// ─────────────────────────────────────────────────────────────────────────────
// WAV loading + resampling helpers (macOS-only: used only by assign_subspeakers)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(target_os = "macos")]
fn load_wav_mono_16k(path: &Path) -> Result<Vec<f32>, SubdiarizeError> {
    let mut reader = crate::wav_file::open(path)?;
    let spec = reader.spec();
    if spec.bits_per_sample != 16 || spec.sample_format != SampleFormat::Int {
        return Err(SubdiarizeError::Hound(WavError::Unsupported));
    }
    let channels = spec.channels as usize;
    let mut mono: Vec<f32> = Vec::with_capacity(reader.len() as usize / channels.max(1));
    let mut chan_buf = vec![0i32; channels];
    let mut chan_idx = 0usize;
    for sample in reader.samples::<i16>() {
        let s = sample?;
        chan_buf[chan_idx] = i32::from(s);
        chan_idx += 1;
        if chan_idx == channels {
            let sum: i32 = chan_buf.iter().copied().sum();
            mono.push(sum.to_f32_lossy() / channels.to_f32_lossy() / f32::from(i16::MAX));
            chan_idx = 0;
        }
    }

    if spec.sample_rate == TARGET_SAMPLE_RATE {
        return Ok(mono);
    }
    Ok(crate::resample::resample_mono(
        &mono,
        spec.sample_rate,
        TARGET_SAMPLE_RATE,
    )?)
}

/// Extract a contiguous slice of mono samples for the half-open window
/// [start_ms, end_ms) at the given sample rate. Clamps to valid range.
fn slice_samples(mono: &[f32], start_ms: u32, end_ms: u32, sample_rate: u32) -> Vec<f32> {
    let at = |ms: u32| {
        usize::try_from(u64::from(ms) * u64::from(sample_rate) / 1000).unwrap_or(usize::MAX)
    };
    let start = at(start_ms);
    let end = at(end_ms);
    let lo = start.min(mono.len());
    let hi = end.min(mono.len());
    mono[lo..hi].to_vec()
}

// ─────────────────────────────────────────────────────────────────────────────
// Pure clustering helpers (tested without sherpa or hound)
// ─────────────────────────────────────────────────────────────────────────────

/// L2-normalize a vector. Returns a zero vector if the norm is 0.
pub fn l2_normalize(v: &[f32]) -> Vec<f32> {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm < 1e-9 {
        return vec![0.0; v.len()];
    }
    v.iter().map(|x| x / norm).collect()
}

/// Dot product of two L2-normalized vectors, equivalent to cosine similarity.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Lloyd's k-means with cosine distance (maximise dot product of L2-normalized
/// embeddings). Runs `KMEANS_RESTARTS` random initializations; returns the
/// assignment from the restart with the best (lowest) inertia.
///
/// `embeddings` must already be L2-normalized. `k` must be ≥ 1 and ≤ len.
pub fn kmeans(embeddings: &[Vec<f32>], k: usize, seed: u64) -> Vec<usize> {
    assert!(!embeddings.is_empty(), "kmeans: empty input");
    assert!(
        k >= 1 && k <= embeddings.len(),
        "kmeans: k={k} out of range"
    );

    if k == 1 {
        return vec![0; embeddings.len()];
    }

    let mut rng = StdRng::seed_from_u64(seed);
    let mut best_assignments: Vec<usize> = vec![0; embeddings.len()];
    let mut best_inertia = f32::NEG_INFINITY;

    for _ in 0..KMEANS_RESTARTS {
        // Random init: pick k distinct seed indices.
        let mut center_indices: Vec<usize> = Vec::with_capacity(k);
        while center_indices.len() < k {
            let idx = rng.random_range(0..embeddings.len());
            if !center_indices.contains(&idx) {
                center_indices.push(idx);
            }
        }
        let mut centroids: Vec<Vec<f32>> = center_indices
            .iter()
            .map(|&i| embeddings[i].clone())
            .collect();

        let mut assignments = vec![0usize; embeddings.len()];
        for _ in 0..KMEANS_MAX_ITER {
            // Assignment step: each embedding → nearest centroid (max cosine sim).
            let mut changed = false;
            for (i, emb) in embeddings.iter().enumerate() {
                let best = (0..k)
                    .max_by(|&a, &b| {
                        cosine_similarity(emb, &centroids[a])
                            .partial_cmp(&cosine_similarity(emb, &centroids[b]))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap_or(0);
                if assignments[i] != best {
                    assignments[i] = best;
                    changed = true;
                }
            }

            // Update step: centroid = L2-normalized mean of assigned embeddings.
            for (c, centroid) in centroids.iter_mut().enumerate() {
                let members: Vec<&Vec<f32>> = assignments
                    .iter()
                    .zip(embeddings.iter())
                    .filter(|(&a, _)| a == c)
                    .map(|(_, e)| e)
                    .collect();
                if members.is_empty() {
                    // Empty cluster: re-seed to a random embedding.
                    *centroid = embeddings[rng.random_range(0..embeddings.len())].clone();
                } else {
                    let dim = members[0].len();
                    let mut mean = vec![0.0f32; dim];
                    for emb in &members {
                        for (m, &x) in mean.iter_mut().zip(emb.iter()) {
                            *m += x;
                        }
                    }
                    *centroid = l2_normalize(&mean);
                }
            }

            if !changed {
                break;
            }
        }

        // Compute inertia = sum of cosine similarities to assigned centroid
        // (higher is better because we maximise cosine similarity).
        let inertia: f32 = embeddings
            .iter()
            .zip(assignments.iter())
            .map(|(e, &c)| cosine_similarity(e, &centroids[c]))
            .sum();

        if inertia > best_inertia {
            best_inertia = inertia;
            best_assignments = assignments;
        }
    }

    best_assignments
}

/// Mean silhouette coefficient for the given cluster assignments.
///
/// For k=1, returns 0.0 (undefined; we use 0 as a neutral baseline so k>1
/// only wins when it genuinely improves separation).
pub fn silhouette(embeddings: &[Vec<f32>], assignments: &[usize], k: usize) -> f32 {
    if k <= 1 || embeddings.len() < 2 {
        return 0.0;
    }

    // Cosine *distance* = 1 - cosine similarity (both are L2-normalized).
    let dist = |a: &[f32], b: &[f32]| -> f32 { 1.0 - cosine_similarity(a, b) };

    let n = embeddings.len();
    let mut total = 0.0f32;
    let mut counted = 0u32;

    for i in 0..n {
        let ci = assignments[i];

        // a(i): mean distance to all other points in the same cluster.
        let same: Vec<f32> = (0..n)
            .filter(|&j| j != i && assignments[j] == ci)
            .map(|j| dist(&embeddings[i], &embeddings[j]))
            .collect();
        if same.is_empty() {
            // Singleton cluster — silhouette is 0 by convention.
            counted += 1;
            continue;
        }
        let a = same.iter().sum::<f32>() / same.len().to_f32_lossy();

        // b(i): mean distance to all points in the nearest OTHER cluster.
        let b = (0..k)
            .filter(|&c| c != ci)
            .map(|c| {
                let others: Vec<f32> = (0..n)
                    .filter(|&j| assignments[j] == c)
                    .map(|j| dist(&embeddings[i], &embeddings[j]))
                    .collect();
                if others.is_empty() {
                    f32::INFINITY
                } else {
                    others.iter().sum::<f32>() / others.len().to_f32_lossy()
                }
            })
            .fold(f32::INFINITY, f32::min);

        if b.is_finite() {
            let s = (b - a) / a.max(b);
            total += s;
            counted += 1;
        }
    }

    if counted == 0 {
        0.0
    } else {
        total / counted.to_f32_lossy()
    }
}

/// Try k=1..=k_max; return the k with the highest silhouette score.
/// k=1 baseline is 0.0; only k>1 can beat it when clusters are well-separated.
#[cfg(target_os = "macos")]
fn choose_k(embeddings: &[Vec<f32>], k_max: usize) -> usize {
    if k_max == 1 || embeddings.len() == 1 {
        return 1;
    }

    let mut best_k = 1;
    let mut best_score = 0.0f32;

    for k in 1..=k_max.min(embeddings.len()) {
        let assignments = kmeans(embeddings, k, KMEANS_SEED);
        let score = silhouette(embeddings, &assignments, k);
        if score > best_score {
            best_score = score;
            best_k = k;
        }
    }

    best_k
}

/// Build a mapping from cluster id → 1-based display label ordered by first
/// appearance in the `assignments` slice.
///
/// Example: assignments = [1, 0, 1, 0] → map = {1 → 1, 0 → 2}
/// (cluster 1 appears first, so it becomes label 1; cluster 0 is label 2).
pub fn first_appearance_labels(assignments: &[usize], k: usize) -> Vec<usize> {
    let mut label_map = vec![0usize; k];
    let mut seen = vec![false; k];
    let mut next_label = 1usize;
    for &cluster in assignments {
        if cluster < k && !seen[cluster] {
            label_map[cluster] = next_label;
            seen[cluster] = true;
            next_label += 1;
        }
    }
    // Any cluster never assigned (k > distinct clusters): give it a label anyway.
    for c in 0..k {
        if !seen[c] {
            label_map[c] = next_label;
            next_label += 1;
        }
    }
    label_map
}

/// Build one [`ClusterCentroid`] per cluster, ordered by first-appearance label
/// (i.e. `them_1`, `them_2`, …).
///
/// `label_map[cluster_id] = 1-based display label` — we invert it to iterate
/// in label order. The centroid embedding is the L2-normalized mean of all
/// member embeddings. `first_seen_ms` is the minimum `start_ms` among segments
/// belonging to that cluster.
fn build_centroids(
    embeddings: &[Vec<f32>],
    assignments: &[usize],
    k: usize,
    label_map: &[usize],
    them_indices: &[usize],
    segments: &[TranscriptSegment],
) -> Vec<ClusterCentroid> {
    // Invert label_map: label (1-based) → cluster_id.
    let mut label_to_cluster = vec![0usize; k + 1]; // index 0 unused
    for (cluster_id, &label) in label_map.iter().enumerate() {
        if label <= k {
            label_to_cluster[label] = cluster_id;
        }
    }

    (1..=k)
        .map(|label| {
            let cluster_id = label_to_cluster[label];

            // Collect member embeddings and their segment start_ms.
            let dim = embeddings.first().map_or(0, |e| e.len());
            let mut mean = vec![0.0f32; dim];
            let mut first_seen_ms = u32::MAX;
            let mut count = 0usize;

            for (local_i, &seg_idx) in them_indices.iter().enumerate() {
                if assignments[local_i] == cluster_id {
                    let emb = &embeddings[local_i];
                    for (m, &x) in mean.iter_mut().zip(emb.iter()) {
                        *m += x;
                    }
                    let start = segments[seg_idx].start_ms;
                    if start < first_seen_ms {
                        first_seen_ms = start;
                    }
                    count += 1;
                }
            }

            // L2-normalize the mean (or zero-vector if cluster is empty).
            if count > 0 {
                for x in mean.iter_mut() {
                    *x /= count.to_f32_lossy();
                }
            }
            let centroid_embedding = l2_normalize(&mean);

            ClusterCentroid {
                cluster_label: SpeakerId::Cluster(u32::try_from(label).unwrap_or(u32::MAX))
                    .to_raw(),
                embedding: centroid_embedding,
                first_seen_ms: if first_seen_ms == u32::MAX {
                    0
                } else {
                    first_seen_ms
                },
            }
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase Vision: OCR name correlation
// ─────────────────────────────────────────────────────────────────────────────

/// Minimum number of OCR votes before suggesting a name for review.
const MIN_NAME_VOTES: u32 = 5;

/// ±ms window around each segment to search for OCR observations.
const OCR_WINDOW_MS: u32 = 2_000;

/// Unverified screen-name hint, never a speaker identity or voice enrollment.
#[derive(Debug, PartialEq, Eq)]
pub struct OcrNameHint {
    pub cluster_id: String,
    pub candidate_name: String,
}

/// Correlate screen names for possible review without changing transcript IDs.
/// A persistent pinned tile can win every vote while somebody else speaks.
/// OCR has no active-speaker evidence, so callers must not apply these hints
/// automatically or use them to link voice profiles.
pub fn ocr_name_hints(
    segments: &[TranscriptSegment],
    observations: &[OcrObservation],
) -> Vec<OcrNameHint> {
    let mut hints = Vec::new();
    if observations.is_empty() {
        return hints;
    }

    // Collect distinct "them_N" cluster labels.
    let cluster_labels: Vec<String> = {
        let mut labels: Vec<String> = segments
            .iter()
            .filter_map(|s| s.speaker_id.as_deref())
            .filter(|id| id.starts_with("them_"))
            .map(str::to_owned)
            .collect();
        labels.sort_unstable();
        labels.dedup();
        labels
    };

    for label in &cluster_labels {
        // Gather time windows for this cluster.
        let mut name_counts: HashMap<String, u32> = HashMap::new();

        for seg in segments
            .iter()
            .filter(|s| s.speaker_id.as_deref() == Some(label.as_str()))
        {
            let win_start = seg.start_ms.saturating_sub(OCR_WINDOW_MS);
            let win_end = seg.end_ms.saturating_add(OCR_WINDOW_MS);
            for obs in observations
                .iter()
                .filter(|o| o.timestamp_ms >= win_start && o.timestamp_ms <= win_end)
            {
                *name_counts.entry(obs.text.clone()).or_insert(0) += 1;
            }
        }

        if let Some((winner, _count)) = pick_dominant(&name_counts) {
            hints.push(OcrNameHint {
                cluster_id: label.clone(),
                candidate_name: winner,
            });
        }
    }
    hints
}

/// Return the dominant name from a vote map if:
/// - the winner has `≥ MIN_NAME_VOTES` total votes, AND
/// - the winner has `≥ 1.5×` the runner-up count.
///
/// Returns `None` if the map is empty, the threshold isn't met, or there
/// aren't enough votes.
pub fn pick_dominant(counts: &HashMap<String, u32>) -> Option<(String, u32)> {
    let mut sorted: Vec<(&String, u32)> = counts.iter().map(|(k, &v)| (k, v)).collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));

    let (top_name, top_count) = sorted.first()?;
    if *top_count < MIN_NAME_VOTES {
        return None;
    }
    let runner_up_count = sorted.get(1).map_or(0, |(_, c)| *c);
    let margin = top_count.to_f32_lossy() / (runner_up_count.to_f32_lossy() + 1.0);
    if margin >= 1.5 {
        Some(((*top_name).clone(), *top_count))
    } else {
        None
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
