//! Per-cluster centroid produced by sherpa-onnx sub-speaker
//! clustering, used for cross-meeting identity matching against
//! PersonProfile.voice_embedding. `CentroidsFile` wraps them so the
//! daemon can embed linking settings alongside the vectors.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClusterCentroid {
    /// "them_1", "them_2", ... — matches segment.speaker_id values.
    pub cluster_label: String,
    /// L2-normalized embedding (typically 512 floats).
    pub embedding: Vec<f32>,
    /// Earliest segment.start_ms in this cluster (used for tie-breaking).
    pub first_seen_ms: u32,
}

/// Wrapper written to `centroids.json` by the capture daemon (Phase 3d).
/// Bundles the cluster vectors together with the linking settings that
/// were active when the recording was made, so the server-side hook can
/// honour per-session thresholds without a separate IPC round-trip.
///
/// `#[serde(default)]` on all fields ensures that centroids.json files
/// from Phase 3c (which were a bare `Vec<ClusterCentroid>`) are NOT
/// readable as `CentroidsFile` — the new format is a different shape.
/// Back-compat is intentionally not required because centroids.json is
/// ephemeral daemon state (not precious user data).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CentroidsFile {
    /// Cosine similarity threshold used by the server linking hook.
    #[serde(default = "default_linking_threshold")]
    pub linking_threshold: f32,
    /// When false the server never auto-links — every cluster becomes a
    /// fresh "Speaker N" profile. User links manually via the chip menu.
    #[serde(default = "default_linking_auto")]
    pub linking_auto: bool,
    pub centroids: Vec<ClusterCentroid>,
}

fn default_linking_threshold() -> f32 {
    0.75
}

fn default_linking_auto() -> bool {
    true
}

impl Default for CentroidsFile {
    fn default() -> Self {
        Self {
            linking_threshold: 0.75,
            linking_auto: true,
            centroids: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
