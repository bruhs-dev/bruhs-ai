use super::*;

#[cfg(target_os = "macos")]
#[test]
fn speaker_loader_decodes_the_capture_file() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("audio.wav");
    let wav = bruhs_models::logic::wav::encode_wav_16bit_mono(&[0.0, 0.5], 16_000).unwrap();
    std::fs::write(&path, wav).unwrap();
    let mono = load_wav_mono_16k(&path).unwrap();
    assert_eq!(mono.len(), 2);
    assert!((mono[1] - 0.5).abs() < 0.001);
}

fn make_segment(id: &str, start_ms: u32, end_ms: u32, speaker: Option<&str>) -> TranscriptSegment {
    TranscriptSegment {
        id: id.into(),
        meeting_id: "m-1".into(),
        speaker_id: speaker.map(str::to_owned),
        start_ms,
        end_ms,
        text: "x".into(),
        confidence: 1.0,
        partial: false,
        speaker_confidence: None,
    }
}

// ── k-means ──────────────────────────────────────────────────────────────

#[test]
fn kmeans_two_clear_clusters() {
    // Two tight clouds in 2D: cluster A near [1,0], cluster B near [0,1].
    let cluster_a = [vec![1.0_f32, 0.0], vec![1.0, 0.1], vec![0.9, 0.0]];
    let cluster_b = [vec![0.0_f32, 1.0], vec![0.0, 0.9], vec![0.1, 1.0]];
    let all: Vec<Vec<f32>> = cluster_a.iter().chain(cluster_b.iter()).cloned().collect();
    let normalized: Vec<Vec<f32>> = all.iter().map(|v| l2_normalize(v)).collect();
    let assignments = kmeans(&normalized, 2, 42);

    // All A members in the same cluster, all B members in the same cluster,
    // and the two groups are distinct.
    assert_eq!(assignments[0], assignments[1]);
    assert_eq!(assignments[1], assignments[2]);
    assert_eq!(assignments[3], assignments[4]);
    assert_eq!(assignments[4], assignments[5]);
    assert_ne!(assignments[0], assignments[3]);
}

#[test]
fn kmeans_k1_returns_all_zeros() {
    let embeddings = [vec![1.0_f32, 0.0], vec![0.0, 1.0], vec![-1.0, 0.0]];
    let normalized: Vec<Vec<f32>> = embeddings.iter().map(|v| l2_normalize(v)).collect();
    let assignments = kmeans(&normalized, 1, 42);
    assert!(assignments.iter().all(|&a| a == 0));
}

#[test]
fn kmeans_k_equals_n_all_unique() {
    let embeddings = [vec![1.0_f32, 0.0], vec![0.0, 1.0], vec![0.0, -1.0]];
    let normalized: Vec<Vec<f32>> = embeddings.iter().map(|v| l2_normalize(v)).collect();
    let assignments = kmeans(&normalized, 3, 42);
    // All different.
    assert_ne!(assignments[0], assignments[1]);
    assert_ne!(assignments[0], assignments[2]);
    assert_ne!(assignments[1], assignments[2]);
}

// ── silhouette ───────────────────────────────────────────────────────────

#[test]
fn silhouette_higher_for_well_separated() {
    // Two tight, well-separated clouds.
    let cloud_a = [
        vec![1.0_f32, 0.01, 0.0],
        vec![1.0, -0.01, 0.0],
        vec![0.99, 0.0, 0.01],
    ];
    let cloud_b = [
        vec![0.0_f32, 1.0, 0.01],
        vec![0.0, 1.0, -0.01],
        vec![0.01, 0.99, 0.0],
    ];
    let all: Vec<Vec<f32>> = cloud_a.iter().chain(cloud_b.iter()).cloned().collect();
    let normalized: Vec<Vec<f32>> = all.iter().map(|v| l2_normalize(v)).collect();

    // k=2 should have clearly better silhouette than k=1 (which is 0.0).
    let assignments_2 = kmeans(&normalized, 2, 42);
    let score_2 = silhouette(&normalized, &assignments_2, 2);
    let score_1 = silhouette(&normalized, &[0; 6], 1);

    assert!(
        score_2 > score_1,
        "expected silhouette(k=2)={score_2:.4} > silhouette(k=1)={score_1:.4}"
    );
    assert!(
        score_2 > 0.5,
        "expected high silhouette for well-separated clusters, got {score_2:.4}"
    );
}

#[test]
fn silhouette_k1_is_zero() {
    let embeddings = [vec![1.0_f32, 0.0], vec![0.0, 1.0]];
    let normalized: Vec<Vec<f32>> = embeddings.iter().map(|v| l2_normalize(v)).collect();
    assert_eq!(silhouette(&normalized, &[0; 2], 1), 0.0);
}

// ── first-appearance labels ───────────────────────────────────────────────

#[test]
fn cluster_labels_by_first_appearance() {
    // assignments [1, 0, 1, 0]: cluster 1 appears first → label 1; cluster 0 → label 2.
    let assignments = vec![1, 0, 1, 0];
    let labels = first_appearance_labels(&assignments, 2);
    // cluster 1 → label 1, cluster 0 → label 2.
    assert_eq!(labels[1], 1);
    assert_eq!(labels[0], 2);
}

#[test]
fn cluster_labels_by_first_appearance_sequential() {
    // assignments [0, 1, 2]: cluster 0 appears first → 1, then 1 → 2, then 2 → 3.
    let assignments = vec![0, 1, 2];
    let labels = first_appearance_labels(&assignments, 3);
    assert_eq!(labels[0], 1);
    assert_eq!(labels[1], 2);
    assert_eq!(labels[2], 3);
}

// ── segment label rewriting ───────────────────────────────────────────────

#[test]
fn assign_subspeakers_skips_me_segments() {
    // Build segments: two "me" and two "them" interleaved.
    // We test the rewriting logic in isolation by calling the sub-functions
    // directly (no sherpa, no WAV I/O).
    let mut segs = [
        make_segment("s1", 0, 500, Some("me")),
        make_segment("s2", 500, 1000, Some("them")),
        make_segment("s3", 1000, 1500, Some("me")),
        make_segment("s4", 1500, 2000, Some("them")),
    ];

    // Synthetic embeddings for the two "them" segments.
    let them_indices = [1usize, 3];
    let embeddings = [l2_normalize(&[1.0_f32, 0.0]), l2_normalize(&[1.0, 0.1])];
    let assignments = kmeans(&embeddings, 1, 42); // k=1: both same cluster
    let label_map = first_appearance_labels(&assignments, 1);

    for (local_i, &seg_idx) in them_indices.iter().enumerate() {
        let cluster = assignments[local_i];
        let label = label_map[cluster];
        segs[seg_idx].speaker_id = Some(format!("them_{label}"));
    }

    // "me" segments untouched.
    assert_eq!(segs[0].speaker_id.as_deref(), Some("me"));
    assert_eq!(segs[2].speaker_id.as_deref(), Some("me"));
    // "them" segments rewritten to them_1.
    assert_eq!(segs[1].speaker_id.as_deref(), Some("them_1"));
    assert_eq!(segs[3].speaker_id.as_deref(), Some("them_1"));
}

#[test]
fn two_speakers_split_correctly_via_label_rewrite() {
    // Two clearly separated embeddings → k=2 → labels them_1 / them_2.
    let mut segs = [
        make_segment("s1", 0, 500, Some("them")),
        make_segment("s2", 500, 1000, Some("them")),
    ];
    let them_indices = [0usize, 1];
    let embeddings = [l2_normalize(&[1.0_f32, 0.0]), l2_normalize(&[0.0, 1.0])];
    // Force k=2 (clearly separated → silhouette selects this in the real path).
    let assignments = kmeans(&embeddings, 2, 42);
    let label_map = first_appearance_labels(&assignments, 2);

    for (local_i, &seg_idx) in them_indices.iter().enumerate() {
        let cluster = assignments[local_i];
        let label = label_map[cluster];
        segs[seg_idx].speaker_id = Some(format!("them_{label}"));
    }

    // Both should have distinct sub-speaker labels.
    let lbl0 = segs[0].speaker_id.clone().unwrap();
    let lbl1 = segs[1].speaker_id.clone().unwrap();
    assert!(lbl0.starts_with("them_"), "expected them_N got {lbl0}");
    assert!(lbl1.starts_with("them_"), "expected them_N got {lbl1}");
    assert_ne!(
        lbl0, lbl1,
        "two clearly separate speakers should get different labels"
    );
}

// ── slice_samples ─────────────────────────────────────────────────────────

#[test]
fn slice_samples_extracts_correct_window() {
    // 1 second of 16kHz audio: index 0..16000.
    let mono: Vec<f32> = (0..16_000u16).map(f32::from).collect();
    // Slice 500ms-1000ms → samples 8000..16000.
    let chunk = slice_samples(&mono, 500, 1000, 16_000);
    assert_eq!(chunk.len(), 8000);
    assert!((chunk[0] - 8000.0).abs() < 1e-3);
}

#[test]
fn slice_samples_clamps_to_end() {
    let mono: Vec<f32> = vec![0.0; 100];
    // Ask for beyond the end → should clamp, not panic.
    let chunk = slice_samples(&mono, 0, 60_000, 16_000);
    assert_eq!(chunk.len(), 100);
}

// ── build_centroids ───────────────────────────────────────────────────────

#[test]
fn centroids_have_unit_l2_norm() {
    // Two clear clusters in 2D; build_centroids should return L2-normalized
    // embeddings with norm ≈ 1.0.
    let embeddings = vec![
        l2_normalize(&[1.0_f32, 0.0]),
        l2_normalize(&[1.0, 0.05]),
        l2_normalize(&[0.0, 1.0]),
        l2_normalize(&[0.05, 1.0]),
    ];
    let assignments = kmeans(&embeddings, 2, 42);
    let label_map = first_appearance_labels(&assignments, 2);

    let segs = [
        make_segment("s1", 0, 500, Some("them")),
        make_segment("s2", 500, 1000, Some("them")),
        make_segment("s3", 1000, 1500, Some("them")),
        make_segment("s4", 1500, 2000, Some("them")),
    ];
    let them_indices: Vec<usize> = (0..4).collect();

    let centroids = build_centroids(
        &embeddings,
        &assignments,
        2,
        &label_map,
        &them_indices,
        &segs,
    );

    assert_eq!(centroids.len(), 2);
    for c in &centroids {
        let norm: f32 = c.embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(
            (norm - 1.0).abs() < 1e-5,
            "centroid {} has L2 norm {norm}, expected ≈ 1.0",
            c.cluster_label
        );
    }
}

#[test]
fn centroids_first_seen_ms_is_minimum() {
    let embeddings = vec![l2_normalize(&[1.0_f32, 0.0]), l2_normalize(&[1.0, 0.05])];
    let assignments = vec![0usize, 0]; // both in cluster 0
    let label_map = first_appearance_labels(&assignments, 1);

    let segs = [
        make_segment("s1", 300, 800, Some("them")),
        make_segment("s2", 100, 600, Some("them")),
    ];
    let them_indices: Vec<usize> = vec![0, 1];

    let centroids = build_centroids(
        &embeddings,
        &assignments,
        1,
        &label_map,
        &them_indices,
        &segs,
    );
    assert_eq!(centroids.len(), 1);
    assert_eq!(
        centroids[0].first_seen_ms, 100,
        "first_seen_ms should be the minimum start_ms"
    );
}

// ── l2_normalize ─────────────────────────────────────────────────────────

#[test]
fn l2_normalize_unit_vector() {
    let v = vec![3.0_f32, 4.0];
    let n = l2_normalize(&v);
    let norm: f32 = n.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-6, "norm={norm}");
}

#[test]
fn l2_normalize_zero_vector() {
    let v = vec![0.0_f32, 0.0, 0.0];
    let n = l2_normalize(&v);
    assert!(n.iter().all(|&x| x == 0.0));
}

// ── pick_dominant ─────────────────────────────────────────────────────────

#[test]
fn pick_dominant_clear_winner() {
    let mut counts = std::collections::HashMap::new();
    counts.insert("Alice".to_string(), 10u32);
    counts.insert("Bob".to_string(), 3u32);
    let result = pick_dominant(&counts);
    assert_eq!(result, Some(("Alice".to_string(), 10)));
}

#[test]
fn pick_dominant_not_enough_votes() {
    let mut counts = std::collections::HashMap::new();
    counts.insert("Alice".to_string(), 4u32); // below MIN_NAME_VOTES = 5
    let result = pick_dominant(&counts);
    assert_eq!(result, None);
}

#[test]
fn pick_dominant_too_close() {
    let mut counts = std::collections::HashMap::new();
    counts.insert("Alice".to_string(), 6u32);
    counts.insert("Bob".to_string(), 5u32); // Alice/Bob ratio < 1.5
    let result = pick_dominant(&counts);
    assert_eq!(result, None);
}

#[test]
fn pick_dominant_empty_map() {
    let counts: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    assert_eq!(pick_dominant(&counts), None);
}

// ── unverified OCR hints ──────────────────────────────────────────────────

use bruhs_models::{OcrBoundingBox, OcrObservation};

fn make_ocr_obs(text: &str, timestamp_ms: u32) -> OcrObservation {
    OcrObservation {
        text: text.to_string(),
        bbox: OcrBoundingBox {
            x: 0.1,
            y: 0.1,
            w: 0.2,
            h: 0.05,
        },
        confidence: 0.95,
        timestamp_ms,
    }
}

#[test]
fn dominant_screen_name_is_only_a_hint_and_preserves_cluster_identity() {
    let segs = [
        make_segment("s1", 1000, 2000, Some("them_1")),
        make_segment("s2", 3000, 4000, Some("them_1")),
    ];
    // 8 observations of "Alice" in window of s1 and s2 (±2000ms)
    let observations: Vec<OcrObservation> = (0..8)
        .map(|i| make_ocr_obs("Alice", 1500 + i * 200))
        .collect();
    let original = serde_json::to_value(&segs).unwrap();
    assert_eq!(
        ocr_name_hints(&segs, &observations),
        vec![OcrNameHint {
            cluster_id: "them_1".into(),
            candidate_name: "Alice".into(),
        }]
    );
    assert_eq!(serde_json::to_value(&segs).unwrap(), original);
}

#[test]
fn assign_names_leaves_me_untouched() {
    let segs = [make_segment("s1", 1000, 2000, Some("me"))];
    let observations = vec![make_ocr_obs("Alice", 1500)];
    assert!(ocr_name_hints(&segs, &observations).is_empty());
    assert_eq!(segs[0].speaker_id.as_deref(), Some("me"));
}

#[test]
fn assign_names_no_change_when_no_winner() {
    let segs = [make_segment("s1", 1000, 2000, Some("them_1"))];
    // Only 2 votes — below threshold
    let observations = vec![make_ocr_obs("Alice", 1500), make_ocr_obs("Alice", 1600)];
    assert!(ocr_name_hints(&segs, &observations).is_empty());
    assert_eq!(segs[0].speaker_id.as_deref(), Some("them_1"));
}

#[test]
fn assign_names_no_change_when_observations_empty() {
    let segs = [make_segment("s1", 1000, 2000, Some("them_1"))];
    assert!(ocr_name_hints(&segs, &[]).is_empty());
    assert_eq!(segs[0].speaker_id.as_deref(), Some("them_1"));
}

#[test]
fn pinned_name_cannot_merge_distinct_voices_or_overwrite_a_manual_label() {
    let segs = [
        make_segment("s1", 1000, 2000, Some("them_1")),
        make_segment("s2", 1000, 2000, Some("them_2")),
        make_segment("s3", 1000, 2000, Some("name:Manually chosen")),
    ];
    let observations: Vec<_> = (0..20)
        .map(|i| make_ocr_obs("Pinned participant", 1000 + i * 50))
        .collect();
    let hints = ocr_name_hints(&segs, &observations);
    assert_eq!(hints.len(), 2);
    assert_ne!(hints[0].cluster_id, hints[1].cluster_id);
    assert_eq!(hints[0].candidate_name, hints[1].candidate_name);
    assert_eq!(segs[2].speaker_id.as_deref(), Some("name:Manually chosen"));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("segments.jsonl");
    crate::transcribe::segments_log::write_all(&path, &segs).unwrap();
    let restored = crate::transcribe::segments_log::load_snapshot(&path).unwrap();
    assert_eq!(
        serde_json::to_value(restored).unwrap(),
        serde_json::to_value(segs).unwrap()
    );
}
