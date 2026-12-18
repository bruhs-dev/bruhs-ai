//! Run-card copy, source labels, and interval formatting.
use super::{ReactiveRun, RunOutcome, RunStatus, RunTrigger, SourceKind};
use crate::apps::{SOURCE_KIND_APP, SOURCE_KIND_OTHER};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunNoteTone {
    Muted,
    Warning,
}

pub fn run_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::AwaitingReview => "Awaiting review",
        RunStatus::Queued => "Queued",
        RunStatus::Running => "Running",
        RunStatus::Completed => "Draft ready",
        RunStatus::Failed => "Failed",
        RunStatus::Interrupted => "Interrupted",
        RunStatus::Cancelled => "Cancelled",
        RunStatus::Merged => "Handled with another run",
    }
}

pub fn source_label(kind: &SourceKind) -> &'static str {
    match kind {
        SourceKind::Folder { .. } => "Folder",
        SourceKind::Http { .. } => "Website",
        SourceKind::Command { .. } => "Command",
        SourceKind::Once { .. } => "Once",
        SourceKind::Schedule { .. } => "Schedule",
        SourceKind::Calendar { .. } => "Calendar",
        SourceKind::Webhook => "Webhook",
        SourceKind::AppEvent { .. } => "App event",
        SourceKind::Custom => "Custom event",
        SourceKind::AppPoll { .. } => SOURCE_KIND_APP,
        SourceKind::Other => SOURCE_KIND_OTHER,
    }
}

/// Format milliseconds as decimal seconds (`5000` -> `"5"`, `1500` -> `"1.500"`).
pub fn format_interval_seconds(millis: u64) -> String {
    if millis.is_multiple_of(1_000) {
        (millis / 1_000).to_string()
    } else {
        format!("{}.{:03}", millis / 1_000, millis % 1_000)
    }
}

/// Parse decimal seconds (up to 3 fractional digits) into milliseconds.
pub fn parse_interval_millis(text: &str, allow_zero: bool) -> Result<u64, String> {
    let mut parts = text.trim().split('.');
    let whole = parts
        .next()
        .unwrap_or("")
        .parse::<u64>()
        .map_err(|_| "Enter a number of seconds.".to_string())?;
    let fraction = parts.next().unwrap_or("");
    if parts.next().is_some() || fraction.len() > 3 || !fraction.chars().all(|c| c.is_ascii_digit())
    {
        return Err("Use seconds with at most three decimal places.".into());
    }
    let fraction = format!("{fraction:0<3}")
        .parse::<u64>()
        .map_err(|_| "Enter a number of seconds.".to_string())?;
    let millis = whole
        .checked_mul(1_000)
        .and_then(|value| value.checked_add(fraction))
        .ok_or_else(|| "That interval is too long.".to_string())?;
    if millis == 0 && !allow_zero {
        Err("The interval must be greater than zero.".into())
    } else {
        Ok(millis)
    }
}

/// The first eight Unicode scalar values of a run id.
pub fn short_run_id(id: &str) -> &str {
    id.char_indices().nth(8).map_or(id, |(end, _)| &id[..end])
}

pub fn trigger_label(run: &ReactiveRun) -> &'static str {
    run.trigger.as_ref().map_or("Event", RunTrigger::label)
}

/// `"Notified"` or `"Asked"`; a silent run shows no badge.
pub fn outcome_badge(run: &ReactiveRun) -> Option<&'static str> {
    match run.report.as_ref()?.outcome {
        RunOutcome::Notify => Some("Notified"),
        RunOutcome::Ask => Some("Asked"),
        RunOutcome::Silent => None,
    }
}

/// Plain notes about batching and session continuity, in display order.
pub fn run_notes(run: &ReactiveRun) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(into) = run.merged_into.as_deref() {
        notes.push(format!("Handled with run {}", short_run_id(into)));
    }
    match run.merged_runs.len() {
        0 => {}
        1 => notes.push("Handled 1 more item in this run".to_owned()),
        count => notes.push(format!("Handled {count} more items in this run")),
    }
    if run.fresh_session {
        notes.push("Started a new conversation; memory carried over.".into());
    }
    // A run handled with another one keeps an explanation, not a failure.
    if run.status == RunStatus::Merged {
        notes.extend(run.error.clone());
    }
    notes
}

/// Batching, session, and report notes with tone, in display order.
pub fn run_notes_with_tone(run: &ReactiveRun) -> Vec<(String, RunNoteTone)> {
    let mut notes: Vec<(String, RunNoteTone)> = run_notes(run)
        .into_iter()
        .map(|text| (text, RunNoteTone::Muted))
        .collect();
    if let Some(warning) = report_warning(run) {
        notes.push((warning, RunNoteTone::Warning));
    }
    notes
}

/// The run's error, if it is one. Text on a merged run is informational
/// and appears among its notes instead.
pub fn run_error(run: &ReactiveRun) -> Option<&str> {
    run.error
        .as_deref()
        .filter(|_| run.status != RunStatus::Merged)
}

pub fn report_warning(run: &ReactiveRun) -> Option<String> {
    run.report_warning
        .as_deref()
        .map(|warning| format!("Report note: {warning}"))
}

#[cfg(test)]
mod tests;
