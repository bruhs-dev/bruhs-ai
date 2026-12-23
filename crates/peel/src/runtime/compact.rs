use super::Key;
use std::time::Instant;

/// A compact activity window that shares actions with the primary window.
/// Both keys must name visible controls. The host restores the workspace
/// when the activity ends or the user dismisses the compact window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompactPanel {
    pub title: &'static str,
    pub status: &'static str,
    pub started: Option<Instant>,
    pub expand: Key,
    pub expand_label: &'static str,
    pub action: Key,
    pub action_label: &'static str,
    pub action_title: &'static str,
    pub busy: bool,
}
