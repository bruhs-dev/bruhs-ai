//! Roles and models by task: how the user spreads work across models.
//!
//! A **role** is a named setup for a thread: a model, a native reasoning effort, an
//! access mode and instructions. An agent starts a thread with a role
//! (`message_thread`'s `role`), so one thread can orchestrate while others
//! write or execute on the models the user chose for that work. A project
//! may override any part of a role.
//!
//! **Task models** pick the model for the jobs that are not threads:
//! meeting summaries and second-opinion reviews.
//!
//! Both are stored by each app (web local storage, the desktop state file)
//! and read through here, so the two apps resolve them the same way.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agent::{
    custom_model_selection, model_info, model_label, AgentProvider, PermissionMode,
};
use crate::logic::run_place::claude_effort;

/// Most roles one user keeps.
pub const MAX_ROLES: usize = 12;
/// Longest role name, in characters.
pub const MAX_NAME_CHARS: usize = 40;
/// Longest "use for" line, in characters.
pub const MAX_USE_FOR_CHARS: usize = 160;
/// Longest instructions for one role, in characters.
pub const MAX_INSTRUCTIONS_CHARS: usize = 4_000;

/// A named setup for a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    /// Stable id. Threads and project overrides refer to it, so a rename
    /// keeps them.
    pub id: String,
    pub name: String,
    /// One line telling an agent what to hand this role.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub use_for: String,
    /// Model id. `None` keeps the model of the thread that starts it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Claude or Codex effort. `None` keeps the provider's configured default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Access mode. It can only narrow the mode the user is in; see
    /// [`narrow_access`]. `None` keeps that mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<PermissionMode>,
    /// Added to every turn of a thread with this role.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
}

/// What one project changes about a role. `None` keeps the role's value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleOverride {
    /// Id of the role it changes.
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

impl RoleOverride {
    fn is_empty(&self) -> bool {
        self.model.is_none()
            && self.effort.is_none()
            && self.access.is_none()
            && self.instructions.is_none()
    }
}

/// A role with one project's overrides applied: what a thread runs with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedRole {
    pub id: String,
    pub name: String,
    pub use_for: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Option<PermissionMode>,
    pub instructions: String,
}

/// Every role, and what each project changes about them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBook {
    #[serde(default)]
    pub roles: Vec<Role>,
    /// Overrides by project name, the key thread title instructions use.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_project: BTreeMap<String, Vec<RoleOverride>>,
}

/// The first `max` characters of `text`.
fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A built-in or explicitly routed custom model, or `None`.
fn known_model(model: Option<String>) -> Option<String> {
    model.and_then(|id| {
        if model_info(&id).is_some() {
            Some(id)
        } else {
            custom_model_selection(&id).map(|model| model.into_inner())
        }
    })
}

/// An app-supported native reasoning effort level, or `None`.
fn known_effort(effort: Option<String>) -> Option<String> {
    effort
        .as_deref()
        .and_then(claude_effort)
        .map(str::to_string)
}

/// One line with no control characters, clipped.
fn one_line(text: &str, max: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    clip(cleaned.trim(), max)
}

impl Role {
    fn sanitize(&mut self) {
        self.name = one_line(&self.name, MAX_NAME_CHARS);
        self.use_for = one_line(&self.use_for, MAX_USE_FOR_CHARS);
        self.model = known_model(self.model.take());
        self.effort = known_effort(self.effort.take());
        self.instructions = clip(self.instructions.trim(), MAX_INSTRUCTIONS_CHARS);
    }
}

impl RoleBook {
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty()
    }

    /// The role `reference` names: its id, or its name in any case.
    pub fn find(&self, reference: &str) -> Option<&Role> {
        let reference = reference.trim();
        self.roles
            .iter()
            .find(|role| role.id == reference)
            .or_else(|| {
                self.roles
                    .iter()
                    .find(|role| role.name.eq_ignore_ascii_case(reference))
            })
    }

    /// What `project` changes about the role `id`.
    pub fn override_for(&self, project: &str, id: &str) -> Option<&RoleOverride> {
        self.by_project
            .get(project)?
            .iter()
            .find(|change| change.role == id)
    }

    /// The role `reference` names, as it runs in `project`.
    pub fn resolve(&self, reference: &str, project: &str) -> Option<ResolvedRole> {
        let role = self.find(reference)?;
        let change = self.override_for(project, &role.id);
        Some(ResolvedRole {
            id: role.id.clone(),
            name: role.name.clone(),
            use_for: role.use_for.clone(),
            model: change
                .and_then(|change| change.model.clone())
                .or_else(|| role.model.clone()),
            effort: change
                .and_then(|change| change.effort.clone())
                .or_else(|| role.effort.clone()),
            access: change.and_then(|change| change.access).or(role.access),
            instructions: change
                .and_then(|change| change.instructions.clone())
                .unwrap_or_else(|| role.instructions.clone()),
        })
    }

    /// Every role as it runs in `project`, in the user's order.
    pub fn resolved(&self, project: &str) -> Vec<ResolvedRole> {
        self.roles
            .iter()
            .filter_map(|role| self.resolve(&role.id, project))
            .collect()
    }

    /// A name no other role has: `name`, or `name 2`, `name 3`, ….
    fn free_name(&self, name: &str, except: Option<&str>) -> String {
        let base = one_line(name, MAX_NAME_CHARS);
        let base = if base.is_empty() {
            "Role".to_string()
        } else {
            base
        };
        let taken = |candidate: &str| {
            self.roles.iter().any(|role| {
                Some(role.id.as_str()) != except && role.name.eq_ignore_ascii_case(candidate)
            })
        };
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|n| {
                let suffix = format!(" {n}");
                format!(
                    "{}{suffix}",
                    clip(&base, MAX_NAME_CHARS.saturating_sub(suffix.len()))
                )
            })
            .find(|candidate| !taken(candidate))
            .unwrap_or(base)
    }

    /// Add a role called `name`. Returns its id, or `None` at [`MAX_ROLES`].
    pub fn add(&mut self, name: &str) -> Option<String> {
        if self.roles.len() >= MAX_ROLES {
            return None;
        }
        let id = crate::Uuid::new_v4().to_string();
        let name = self.free_name(name, None);
        self.roles.push(Role {
            id: id.clone(),
            name,
            ..Role::default()
        });
        Some(id)
    }

    /// Remove the role `id` and every project's override of it.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.roles.len();
        self.roles.retain(|role| role.id != id);
        for changes in self.by_project.values_mut() {
            changes.retain(|change| change.role != id);
        }
        self.by_project.retain(|_, changes| !changes.is_empty());
        self.roles.len() != before
    }

    /// Change the role `id`. Its fields are cleaned afterwards and its name
    /// kept unique; its id cannot change. `false` when there is no such role.
    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut Role)) -> bool {
        let Some(index) = self.roles.iter().position(|role| role.id == id) else {
            return false;
        };
        let mut role = self.roles[index].clone();
        change(&mut role);
        role.id = id.to_string();
        role.sanitize();
        role.name = self.free_name(&role.name, Some(id));
        self.roles[index] = role;
        true
    }

    /// Change what `project` overrides for the role `id`. An override that
    /// ends up changing nothing is dropped. `false` when there is no such
    /// role or `project` is blank.
    pub fn update_override(
        &mut self,
        project: &str,
        id: &str,
        change: impl FnOnce(&mut RoleOverride),
    ) -> bool {
        if project.trim().is_empty() || !self.roles.iter().any(|role| role.id == id) {
            return false;
        }
        let changes = self.by_project.entry(project.to_string()).or_default();
        let index = match changes.iter().position(|change| change.role == id) {
            Some(index) => index,
            None => {
                changes.push(RoleOverride {
                    role: id.to_string(),
                    ..RoleOverride::default()
                });
                changes.len() - 1
            }
        };
        let entry = &mut changes[index];
        change(entry);
        entry.role = id.to_string();
        entry.model = known_model(entry.model.take());
        entry.effort = known_effort(entry.effort.take());
        entry.instructions = entry
            .instructions
            .take()
            .map(|text| clip(text.trim(), MAX_INSTRUCTIONS_CHARS))
            .filter(|text| !text.is_empty());
        if entry.is_empty() {
            changes.remove(index);
        }
        self.by_project.retain(|_, changes| !changes.is_empty());
        true
    }

    /// A stored book made safe to use: fields cleaned, unknown models and
    /// efforts dropped, ids and names unique, overrides of missing roles
    /// removed, at most [`MAX_ROLES`].
    #[must_use]
    pub fn sanitized(self) -> Self {
        let mut book = Self::default();
        for mut role in self.roles {
            if book.roles.len() >= MAX_ROLES {
                break;
            }
            if role.id.trim().is_empty() || book.roles.iter().any(|kept| kept.id == role.id) {
                continue;
            }
            role.sanitize();
            role.name = book.free_name(&role.name, None);
            book.roles.push(role);
        }
        for (project, changes) in self.by_project {
            for change in changes {
                let id = change.role.clone();
                book.update_override(&project, &id, |entry| *entry = change);
            }
        }
        book
    }
}

/// How much a mode lets an agent do without asking.
const fn access_rank(mode: PermissionMode) -> u8 {
    match mode {
        PermissionMode::Plan => 0,
        PermissionMode::Default => 1,
        PermissionMode::AcceptEdits => 2,
        PermissionMode::BypassPermissions => 3,
    }
}

/// The access a thread with a role runs with: the stricter of the mode the
/// user is in and the role's. A role can make a reviewer read-only; it can
/// never give an agent more than the user's own mode, or an agent could
/// start a thread with a looser role to get around it.
pub fn narrow_access(current: PermissionMode, role: Option<PermissionMode>) -> PermissionMode {
    match role {
        Some(role) if access_rank(role) < access_rank(current) => role,
        _ => current,
    }
}

/// A stamp of the role instructions a provider session was started with;
/// `None` for no instructions.
///
/// A session keeps the instructions it started with: the Claude CLI ignores
/// a new appended system prompt when it resumes a session, and Codex reads a
/// thread's context only when a session opens. A thread saves this stamp
/// with its session, and [`instructions_changed`] says when the session can
/// no longer be resumed as it is.
pub fn instructions_stamp(instructions: Option<&str>) -> Option<String> {
    let text = instructions
        .map(str::trim)
        .filter(|text| !text.is_empty())?;
    // FNV-1a, written out: a saved stamp must mean the same in every build.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(format!("{hash:016x}"))
}

/// Whether a thread's saved session holds other instructions than the ones
/// it runs with now: its role was set or removed with `/role`, or edited in
/// Settings. Its next turn then starts a new session that carries the
/// conversation so far, the way a change of provider does.
pub fn instructions_changed(session_stamp: Option<&str>, instructions: Option<&str>) -> bool {
    session_stamp != instructions_stamp(instructions).as_deref()
}

/// What `/role` does to a thread's role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleWrite {
    Keep,
    /// Give the thread this role. Its model, when it names one, becomes the
    /// thread's model.
    Set(ResolvedRole),
    Remove,
}

/// The outcome of `/role [name]`: the write, and the line to show the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleCommand {
    pub write: RoleWrite,
    pub notice: String,
}

/// Shown when there is no thread to give a role to.
pub const ROLE_NEEDS_THREAD: &str = "Send a message first: a role belongs to a thread.";

/// `/role none` and friends remove the role. A role with one of these names
/// is still found first.
const REMOVE_WORDS: [&str; 3] = ["none", "off", "clear"];

/// The roles by name, for a notice.
fn role_names(roles: &[ResolvedRole]) -> String {
    roles
        .iter()
        .map(|role| role.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `/role [name]` typed in a thread of `project` whose role id is `current`.
///
/// No argument shows the role and the roles there are. A role's name (in
/// any case) gives the thread that role. `none`, `off` or `clear` removes
/// it. The user sets their own thread's role, so nothing is refused here;
/// the role's access still only narrows theirs each turn
/// ([`narrow_access`]).
pub fn role_command(
    book: &RoleBook,
    project: &str,
    current: Option<&str>,
    argument: &str,
) -> RoleCommand {
    let keep = |notice: String| RoleCommand {
        write: RoleWrite::Keep,
        notice,
    };
    let argument = argument.trim();
    // A role that was deleted reads as no role.
    let current = current.and_then(|id| book.resolve(id, project));
    let roles = book.resolved(project);
    if argument.is_empty() {
        return keep(match (&current, roles.is_empty()) {
            (Some(role), _) => match &role.model {
                Some(model) => format!(
                    "Role: {} ({}). /role none removes it.",
                    role.name,
                    model_label(model)
                ),
                None => format!("Role: {}. /role none removes it.", role.name),
            },
            (None, true) => "No roles yet. Add one in Settings → General.".to_string(),
            (None, false) => format!(
                "No role. Set one with /role <name>: {}.",
                role_names(&roles)
            ),
        });
    }
    if let Some(role) = book.resolve(argument, project) {
        let notice = match &role.model {
            Some(model) => format!("Role: {}. Model: {}.", role.name, model_label(model)),
            None => format!("Role: {}.", role.name),
        };
        return RoleCommand {
            write: RoleWrite::Set(role),
            notice,
        };
    }
    if REMOVE_WORDS
        .iter()
        .any(|word| argument.eq_ignore_ascii_case(word))
    {
        return match current {
            Some(_) => RoleCommand {
                write: RoleWrite::Remove,
                notice: "Role removed.".to_string(),
            },
            None => keep("No role is set.".to_string()),
        };
    }
    let wanted = one_line(argument, MAX_NAME_CHARS);
    keep(if roles.is_empty() {
        format!("No role named “{wanted}”. Add one in Settings → General.")
    } else {
        format!("No role named “{wanted}”. Roles: {}.", role_names(&roles))
    })
}

/// Models for the jobs that are not threads. `None` keeps the built-in
/// default for that job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskModels {
    /// One next-prompt prediction per completed answer. An explicit false is
    /// always serialized, so a saved opt-out survives future default changes.
    #[serde(default = "suggestions_on", skip_serializing_if = "suggestions_are_on")]
    pub prompt_suggestions: bool,
    /// None uses a lightweight model on the thread's provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion_model: Option<String>,
    /// Meeting summaries. A Claude model: summaries run on the Claude CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// A second opinion written by Claude (on a Codex thread).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_claude: Option<String>,
    /// A second opinion written by Codex (on a Claude thread).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_codex: Option<String>,
}

fn suggestions_on() -> bool {
    true
}
fn suggestions_are_on(value: &bool) -> bool {
    *value
}

impl Default for TaskModels {
    fn default() -> Self {
        Self {
            prompt_suggestions: true,
            suggestion_model: None,
            summary: None,
            review_claude: None,
            review_codex: None,
        }
    }
}

/// A model the pickers offer that `provider` runs, or `None`.
fn provider_model(model: Option<String>, provider: AgentProvider) -> Option<String> {
    model.filter(|id| model_info(id).is_some_and(|info| info.provider == provider))
}

impl TaskModels {
    pub fn suggestion(&self, thread_model: &str) -> &str {
        self.suggestion_model.as_deref().unwrap_or_else(|| {
            crate::logic::prompt_suggestion::default_suggestion_model(AgentProvider::for_model(
                thread_model,
            ))
        })
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The model for a review written by `reviewer`.
    pub fn review(&self, reviewer: AgentProvider) -> Option<&str> {
        match reviewer {
            AgentProvider::Claude => self.review_claude.as_deref(),
            AgentProvider::Codex => self.review_codex.as_deref(),
            AgentProvider::Cursor
            | AgentProvider::Antigravity
            | AgentProvider::Grok
            | AgentProvider::OpenCode
            | AgentProvider::Acp => None,
        }
    }

    /// Stored choices made safe to use: a model its job's provider cannot
    /// run is dropped, so the job falls back to its default.
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            summary: provider_model(self.summary, AgentProvider::Claude),
            prompt_suggestions: self.prompt_suggestions,
            suggestion_model: self.suggestion_model.filter(|id| {
                model_info(id).is_some_and(|model| {
                    matches!(model.provider, AgentProvider::Claude | AgentProvider::Codex)
                })
            }),
            review_claude: provider_model(self.review_claude, AgentProvider::Claude),
            review_codex: provider_model(self.review_codex, AgentProvider::Codex),
        }
    }
}

#[cfg(test)]
mod tests;
