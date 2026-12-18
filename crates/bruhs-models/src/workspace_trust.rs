//! Shared Workspace Trust wire types and summary copy.
//!
//! Untrusted repositories keep project-local hooks, MCP servers, agent
//! settings, submodules, and background Git fetches isolated until the user
//! explicitly trusts the folder.

use serde::{Deserialize, Serialize};

pub const SETTINGS_TITLE: &str = "Trusted folders";
pub const SETTINGS_DESCRIPTION: &str =
    "Revoke saved trust for future runs. Linked worktrees can inherit trust from a trusted main checkout.";

/// Category of executable or side-effect-capable repository configuration
/// detected by passive, symlink-safe filesystem inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceRiskKind {
    /// Executable Git config entries in `.git/config` (`core.fsmonitor`,
    /// `core.hooksPath`, `core.sshCommand`, `diff.*.textconv`, `filter.*`, etc.).
    GitConfig,
    /// Non-sample hook files in `.git/hooks`.
    GitHooks,
    /// Submodule definitions in `.gitmodules`.
    GitSubmodules,
    /// Project-local Claude Code settings (`.claude/settings*.json`).
    ClaudeConfig,
    /// Project-local MCP server definitions (`.mcp.json`).
    McpConfig,
    /// Project-local OpenCode config (`opencode.json*`, `.opencode/`).
    OpenCodeConfig,
    /// Other project-local agent configs (`.codex/config.toml`, `.cursor/*`).
    AgentConfig,
    /// Project scripts in `.bruhs/config.json`.
    ProjectScripts,
}

impl WorkspaceRiskKind {
    /// Short human label for one risk category.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::GitConfig => "Git config",
            Self::GitHooks => "Git hooks",
            Self::GitSubmodules => "Git submodules",
            Self::ClaudeConfig => "Claude settings",
            Self::McpConfig => "MCP servers",
            Self::OpenCodeConfig => "OpenCode config",
            Self::AgentConfig => "Agent config",
            Self::ProjectScripts => "Project scripts",
        }
    }
}

/// One detected executable repository configuration item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRiskItem {
    pub kind: WorkspaceRiskKind,
    pub label: String,
    pub detail: String,
}

/// Trust state and passively detected risks for a project directory.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceTrustStatus {
    pub path: String,
    pub trusted: bool,
    #[serde(default)]
    pub risks: Vec<WorkspaceRiskItem>,
}

impl WorkspaceTrustStatus {
    /// Whether the chat banner should prompt the user about isolated repo configs.
    pub fn should_warn(&self) -> bool {
        !self.trusted && !self.risks.is_empty()
    }
}

/// Concise banner copy describing which untrusted repo configs are isolated.
pub fn banner_summary(risks: &[WorkspaceRiskItem]) -> String {
    let mut labels: Vec<&'static str> = Vec::new();
    for risk in risks {
        let label = risk.kind.short_label();
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    if labels.is_empty() {
        return "Untrusted folder — repo hooks, MCP servers, and project settings are isolated until you trust it.".to_string();
    }
    format!(
        "Untrusted folder — isolated repo configs detected ({}). Hooks, project MCP servers, submodules, and auto-fetch stay blocked until you trust it.",
        labels.join(", ")
    )
}

#[cfg(test)]
mod tests;
