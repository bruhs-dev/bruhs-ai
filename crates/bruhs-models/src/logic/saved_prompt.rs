//! Reusable desktop composer prompts, including their inline context.
use super::context_chip::{join_drafts, ContextChip};
use crate::{EpochMs, Uuid};

pub const STASH_PREVIEW_CHARS: usize = 80;

/// A reusable prompt saved from the composer.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StashEntry {
    pub id: String,
    pub text: String,
    pub at_ms: EpochMs,
    pub source_thread: Option<String>,
    /// Chips whose labels sit in `text`.
    pub chips: Vec<ContextChip>,
}

impl StashEntry {
    pub fn capture(
        text: String,
        source_thread: Option<String>,
        chips: &[ContextChip],
        at_ms: EpochMs,
    ) -> Option<Self> {
        if text.trim().is_empty() {
            return None;
        }
        Some(Self {
            id: Uuid::new_v4().to_string(),
            at_ms,
            source_thread,
            text,
            chips: chips.to_vec(),
        })
    }

    /// Every insertion creates independent chip identities, even when
    /// the same prompt is inserted twice into a single conversation.
    pub fn insert_into(&self, draft: &str, chips: &[ContextChip]) -> (String, Vec<ContextChip>) {
        let mut copied = self.chips.clone();
        for chip in &mut copied {
            chip.id = Uuid::new_v4().to_string();
        }
        join_drafts(draft, chips, &self.text, &copied, false)
    }
}

/// Web `stash_preview`: first line, cut to `max` chars with an ellipsis.
pub fn stash_preview(text: &str, max: usize) -> String {
    let first = text.lines().next().unwrap_or("").trim();
    if first.chars().count() <= max {
        return first.to_string();
    }
    let mut out: String = first.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}
