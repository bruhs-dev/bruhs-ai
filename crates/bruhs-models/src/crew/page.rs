//! The rules and copy a bruh's page shares on every surface: its job line,
//! how its chat pages runs and when the composer is off, how a decided
//! approval reads, and the access levels a model can run.

use super::TranscriptItem;
use super::{level_unavailable, AccessLevel, ApprovalState, BruhSettings, BruhStatus};
use crate::agent::AgentProvider;
use crate::reactive::{OutboxItem, ReactiveRun, ReactiveSnapshot, HISTORY_LIMIT};

/// The job line under a bruh's name: the first line of its instructions
/// with words in it, past Markdown headings and an imported persona's
/// identity block (the paragraph under `IDENTITY_FROM`). Instructions that
/// are only headings show their first line.
#[must_use]
pub fn job_line(instructions: &str) -> &str {
    let mut first = None;
    let mut in_identity = false;
    for line in instructions.lines().map(str::trim) {
        if line.is_empty() {
            in_identity = false;
            continue;
        }
        first.get_or_insert(line);
        if line == crate::imports::IDENTITY_FROM {
            in_identity = true;
        } else if !in_identity && !line.starts_with('#') {
            return line;
        }
    }
    first.unwrap_or_default()
}

/// Puts a page of runs into those already shown, replacing runs it updates.
pub fn merge_runs(shown: &mut Vec<ReactiveRun>, page: Vec<ReactiveRun>) {
    for run in page {
        match shown.iter_mut().find(|known| known.id == run.id) {
            Some(known) => *known = run,
            None => shown.push(run),
        }
    }
}

/// Whether a page this long may have older runs behind it.
#[must_use]
pub fn may_have_more(page_len: usize) -> bool {
    page_len >= HISTORY_LIMIT
}

/// Why the composer is off for a bruh in this state.
#[must_use]
pub fn composer_block(status: Option<BruhStatus>) -> Option<&'static str> {
    match status? {
        BruhStatus::Paused => Some("This bruh is paused. Resume it to chat."),
        BruhStatus::Off => Some("This bruh is off. Turn it on in Agent workflows to chat."),
        _ => None,
    }
}

/// How a decided approval ended; `None` while it still waits. An expired
/// approval stays open: a late approval still counts.
#[must_use]
pub fn approval_outcome(item: &OutboxItem) -> Option<&'static str> {
    item.resolved_at?;
    Some(
        match item.approval.as_ref().map(|approval| approval.state) {
            Some(ApprovalState::Approved) => "Approved",
            Some(ApprovalState::Denied) => "Denied",
            Some(ApprovalState::Expired) => "Expired",
            Some(ApprovalState::Waiting) | None => "Withdrawn",
        },
    )
}

/// What identifies a line as drawn: a line is redrawn only when this changes,
/// so a reply typed into a card survives unrelated updates, and a new last
/// line scrolls the conversation.
#[must_use]
pub fn line_key(item: &TranscriptItem) -> String {
    match item {
        TranscriptItem::Owner {
            run_id, pending, ..
        } => format!("owner:{run_id}:{pending}"),
        TranscriptItem::Bruh {
            run_id,
            text,
            failed,
            ..
        } => format!("bruh:{run_id}:{failed}:{text}"),
        TranscriptItem::Review { run_id, .. } => format!("review:{run_id}"),
        TranscriptItem::Card { item } => format!(
            "card:{}:{}:{:?}",
            item.id,
            item.resolved_at.is_some(),
            item.approval.as_ref().map(|approval| approval.state)
        ),
    }
}

/// What a bruh's chat follows, as rooms do (`room::room_follow_key`): the
/// newest run's line and the last line's key. Open cards come from the
/// crew and can stay last while the runs page loads above them; Load
/// earlier puts runs above and changes neither.
#[must_use]
pub fn chat_follow_key(lines: &[TranscriptItem]) -> (Option<String>, Option<String>) {
    let newest = lines
        .iter()
        .rev()
        .find(|line| !matches!(line, TranscriptItem::Card { .. }))
        .map(line_key);
    (newest, lines.last().map(line_key))
}

/// The text a chat line draws as Markdown, as a room does
/// (`room::room_markdown`): what the bruh answered, unless it failed.
#[must_use]
pub fn chat_markdown(item: &TranscriptItem) -> Option<&str> {
    match item {
        TranscriptItem::Bruh {
            text,
            failed: false,
            ..
        } => Some(text),
        _ => None,
    }
}

/// Each access level in display order, with why `model` can't run it.
#[must_use]
pub fn access_options(model: &str) -> Vec<(AccessLevel, Option<&'static str>)> {
    let provider = AgentProvider::for_model(model);
    [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full]
        .into_iter()
        .map(|level| (level, level_unavailable(level, provider)))
        .collect()
}

/// `level`, or Read only when `model` can't run it, which the service would
/// otherwise refuse.
#[must_use]
pub fn clamp_level(level: AccessLevel, model: &str) -> AccessLevel {
    if level_unavailable(level, AgentProvider::for_model(model)).is_some() {
        AccessLevel::ReadOnly
    } else {
        level
    }
}

/// The settings a bruh has now, from the snapshot.
#[must_use]
pub fn current_settings(snapshot: &ReactiveSnapshot, agent_id: &str) -> Option<BruhSettings> {
    let agent = snapshot.agents.iter().find(|agent| agent.id == agent_id)?;
    let state = snapshot
        .bruhs
        .iter()
        .find(|bruh| bruh.agent_id == agent_id)?;
    Some(BruhSettings {
        name: agent.name.clone(),
        instructions: agent.instructions.clone(),
        model: agent.model.clone(),
        effort: state.effort.clone(),
        look: state.look.clone(),
        access: state.access.clone(),
        computer: state.computer,
        vault: state.vault.clone(),
    })
}

#[cfg(test)]
mod tests;
