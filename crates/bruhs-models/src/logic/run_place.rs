//! Where a new thread runs: the current checkout, a new worktree, or the
//! previous worktree. Claude effort levels are the ones `claude --help`
//! lists for `--effort`.

pub mod branch_naming;

use serde::{Deserialize, Serialize};

/// Prefix for the stable thread identity and the default thread-ID naming mode.
pub const WORKTREE_BRANCH_PREFIX: &str = "bruhs/";

/// `--effort` values Claude Code 2.1.311 accepts.
pub const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The workspace menu on a new thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceChoice {
    /// Run in the project's checkout.
    #[default]
    Checkout,
    /// Create a worktree from the selected base branch on the first send.
    NewWorktree,
    /// Run in the last worktree this client created.
    PreviousWorktree,
}

impl WorkspaceChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checkout => "Current checkout",
            Self::NewWorktree => "New worktree",
            Self::PreviousWorktree => "Previous worktree",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checkout => "checkout",
            Self::NewWorktree => "new_worktree",
            Self::PreviousWorktree => "previous_worktree",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "new_worktree" => Self::NewWorktree,
            "previous_worktree" => Self::PreviousWorktree,
            _ => Self::Checkout,
        }
    }
}

/// Settings used only when creating a new checkout for an agent thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorktreePreferences {
    pub start_from_remote: bool,
    pub submodules: WorktreeSubmodules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeSubmodules {
    /// Resolve the repository policy at checkout time, with recursive initialization by default.
    FromProject,
    #[default]
    None,
    TopLevel,
    Recursive,
}

impl WorktreeSubmodules {
    pub fn parse_choice(key: &str) -> Option<Self> {
        Some(match key {
            "none" => Self::None,
            "top-level" => Self::TopLevel,
            "recursive" => Self::Recursive,
            _ => return None,
        })
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::FromProject => "inherit",
            Self::None => "none",
            Self::TopLevel => "top-level",
            Self::Recursive => "recursive",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::FromProject => "Inherit",
            Self::None => "None",
            Self::TopLevel => "Top level only",
            Self::Recursive => "Recursive",
        }
    }
}

/// A worktree the client can offer as "previous".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedWorktree {
    pub path: String,
    pub branch: String,
    pub label: String,
}

/// `Some` when `value` is one of [`CLAUDE_EFFORTS`].
pub fn claude_effort(value: &str) -> Option<&'static str> {
    CLAUDE_EFFORTS.iter().copied().find(|level| *level == value)
}

/// Branch name for a worktree of `thread_id`: `bruhs/` plus up to 12 hex digits.
pub fn worktree_branch(thread_id: &str) -> String {
    let slug: String = thread_id
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(12)
        .flat_map(|c| c.to_lowercase())
        .collect();
    let slug = if slug.is_empty() {
        "thread".to_string()
    } else {
        slug
    };
    format!("{WORKTREE_BRANCH_PREFIX}{slug}")
}

/// One path component for the project directory under the worktrees root.
pub fn worktree_project_dir(project_path: &str) -> String {
    let name = project_path
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("project");
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if safe.is_empty() {
        "project".to_string()
    } else {
        safe
    }
}

/// Directory name for `branch`, with slashes turned into hyphens.
pub fn worktree_dir_name(branch: &str) -> String {
    branch.replace('/', "-")
}

/// Where the first send of a thread should run. Later sends stay put.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstSend {
    /// Keep the thread's project path.
    Stay,
    /// `git worktree add -b branch` from `base` in the project.
    Create { base: String, branch: String },
    /// Run in a worktree this client already created.
    UsePath { path: String, branch: String },
}

/// Decide the first send. A locked thread, and a thread with no project,
/// stays where it is. `base_branch` empty means the current git branch.
pub fn first_send(
    run_locked: bool,
    choice: WorkspaceChoice,
    project_path: Option<&str>,
    base_branch: &str,
    current_branch: Option<&str>,
    previous: Option<&RememberedWorktree>,
    thread_id: &str,
) -> Result<FirstSend, &'static str> {
    if run_locked || project_path.is_none() {
        return Ok(FirstSend::Stay);
    }
    match choice {
        WorkspaceChoice::Checkout => Ok(FirstSend::Stay),
        WorkspaceChoice::NewWorktree => {
            let base = if !base_branch.is_empty() {
                base_branch
            } else if let Some(current) = current_branch {
                current
            } else {
                return Err("Wait for the branch list, then choose a base branch.");
            };
            if !crate::logic::git::is_valid_branch(base) {
                return Err("Choose a branch this repository has.");
            }
            Ok(FirstSend::Create {
                base: base.to_string(),
                branch: worktree_branch(thread_id),
            })
        }
        WorkspaceChoice::PreviousWorktree => match previous {
            Some(prev) if !prev.path.is_empty() => Ok(FirstSend::UsePath {
                path: prev.path.clone(),
                branch: prev.branch.clone(),
            }),
            _ => Err("No previous worktree."),
        },
    }
}

#[cfg(test)]
mod tests;
