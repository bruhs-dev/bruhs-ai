//! Saved project commands shared by the desktop clients and worktree setup.
use serde::{Deserialize, Serialize};

/// Lifecycle options stored with a project action in the owner profile.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectActionLifecycle {
    pub run_on_worktree_create: bool,
    pub wait_for_setup: bool,
    pub run_on_settle: bool,
    pub stop_on_settle: bool,
}

/// A command saved in Bruhs project settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAction {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub auto_open_preview: bool,
    #[serde(flatten)]
    pub lifecycle: ProjectActionLifecycle,
}

impl ProjectAction {
    /// A setup step must finish before its worktree is ready for the thread.
    pub fn setup_step(&self) -> Option<SetupAction> {
        (self.lifecycle.run_on_worktree_create && self.lifecycle.wait_for_setup).then(|| {
            SetupAction {
                id: self.id.clone(),
                name: self.name.clone(),
                command: self.command.clone(),
            }
        })
    }
}

#[derive(Clone, Debug)]
pub struct SetupAction {
    pub id: String,
    pub name: String,
    pub command: String,
}
