use super::Snapshot;
use bruhs_models::EpochMs;
use std::collections::HashMap;

/// Optional display context for one background task. Hosts pass only the
/// filtered caption and a validated start or end time for the current state.
#[derive(Default)]
pub struct TaskDetails {
    pub subtitle: Option<String>,
    pub timestamp: Option<EpochMs>,
}

/// A single registry update with display context keyed by the task ID.
pub struct TaskListing {
    pub snapshot: Snapshot,
    pub details: HashMap<String, TaskDetails>,
}

impl From<Snapshot> for TaskListing {
    fn from(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            details: HashMap::new(),
        }
    }
}
