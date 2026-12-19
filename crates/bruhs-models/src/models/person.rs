use crate::Uuid;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Tone,
    Topic,
    Decision,
    ActionItemOwner,
    Quote,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonObservation {
    pub at_meeting_id: String,
    pub kind: ObservationKind,
    pub text: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersonProfile {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Optional voice fingerprint, populated by diarization.
    #[serde(default)]
    pub voice_embedding: Option<Vec<f32>>,
    #[serde(default)]
    pub observations: Vec<PersonObservation>,
    /// When false, new observations are silently dropped for this profile even
    /// if the global `extract_observations` toggle is on. Existing observations
    /// are preserved. Defaults to true for back-compat with legacy records that
    /// lack this field.
    #[serde(default = "default_tracked")]
    pub tracked: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A server-confirmed redirect to the currently live contact after one or more merges.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PersonMergeResolution {
    pub source_id: String,
    pub target: PersonProfile,
}

/// The case-folded key that identifies a contact name or alias for matching.
///
/// Every store and surface must match names through this key. A per-person
/// opt-out is only as strong as the matcher: an ASCII-only comparison let
/// `ZOË` miss an opted-out `Zoë` and mint a fresh, tracked profile.
pub fn person_name_key(name: &str) -> String {
    name.to_lowercase()
}

/// Whether two contact names or aliases refer to the same name.
pub fn person_names_match(left: &str, right: &str) -> bool {
    left == right || person_name_key(left) == person_name_key(right)
}

fn default_tracked() -> bool {
    true
}

impl PersonProfile {
    pub fn new(display_name: impl Into<String>) -> Self {
        let now = 0i64; // caller will overwrite via DB upsert; defaults to 0 for tests
        Self {
            id: Uuid::new_v4().to_string(),
            display_name: display_name.into(),
            aliases: Vec::new(),
            voice_embedding: None,
            observations: Vec::new(),
            tracked: true,
            created_at: now,
            updated_at: now,
        }
    }
}

#[cfg(test)]
mod tests;
