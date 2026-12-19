//! The app-owned lines both apps show for a read, an export row, a persona
//! and a memory proposal. Each fills one template from [`super::ALL_COPY`];
//! names, paths and other user values are placed as they are.

use super::{
    plural, BatchCounts, FileUse, ImportBatch, PersonaCandidate, SkipReason, ATTACHED_TEMPLATE,
    ATTACHMENT_TEMPLATE, BATCH_SUMMARY_TEMPLATE, BEST_EFFORT_SUFFIX, CUT_CHATS_MANY, CUT_CHATS_ONE,
    CUT_SHORT_MANY, CUT_SHORT_ONE, DROPPED_BRANCHES_MANY, DROPPED_BRANCHES_ONE, DUPLICATES_MANY,
    DUPLICATES_ONE, IDENTITY_DROPPED_MANY, IDENTITY_DROPPED_ONE, IMPORTED_TEMPLATE,
    IMPORTING_TEMPLATE, INSTRUCTIONS_FROM_TEMPLATE, LOGS_LEFT_OUT_MANY, LOGS_LEFT_OUT_ONE,
    LOOKED_IN_TEMPLATE, MEMORY_FOUND_TEMPLATE, MEMORY_FROM_TEMPLATE, MEMORY_PROPOSED_TEMPLATE,
    MEMORY_WAITS, NAMES_MORE_TEMPLATE, NOT_IMPORTED_TEMPLATE, OVER_LIMIT_MANY, OVER_LIMIT_ONE,
    PERSONA_CLIPPED, READING_ONE_FILE_TEMPLATE, READING_TEMPLATE, ROWS_SHOWN_TEMPLATE,
    ROW_DETAIL_TEMPLATE, SKIPPED_EMPTY_MANY, SKIPPED_EMPTY_ONE, SKIPPED_FILES_MANY,
    SKIPPED_FILES_ONE, SKIPPED_LINK_TEMPLATE, SKIPPED_NOT_A_FILE_TEMPLATE,
    SKIPPED_TOO_LARGE_TEMPLATE, SKIPPED_UNKNOWN_MANY, SKIPPED_UNKNOWN_ONE,
    SKIPPED_UNREADABLE_TEMPLATE, STARTS_READ_ONLY,
};
use crate::logic::portable::{ImportCandidate, ImportSource};
use crate::time::{format_relative_ms, EpochMs, RelativeTimeStyle};

/// `template` with each `{slot}` replaced by its value, in one pass, so a
/// value that itself holds `{name}` is placed as it is. A slot with no
/// value is kept.
pub(super) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let slot = &after[..close];
            values
                .iter()
                .find(|(name, _)| *name == slot)
                .map(|(_, value)| (*value, close))
        });
        match value {
            Some((value, close)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `n` as a wire-sized count for [`plural`].
fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn chats(n: u64) -> String {
    plural(n, "chat", "chats")
}

/// "A", "A and B", "A, B and C".
fn and_list<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [only] => only.as_ref().to_string(),
        [head @ .., last] => {
            let head: Vec<&str> = head.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", head.join(", "), last.as_ref())
        }
    }
}

/// Names a listing line shows before it counts the rest.
const MAX_NAMES_SHOWN: usize = 10;

/// `names` joined by "and", the first [`MAX_NAMES_SHOWN`] of them and then
/// how many more, so a folder of thousands of names stays one short line.
fn first_names(names: &[&str]) -> String {
    if names.len() <= MAX_NAMES_SHOWN {
        return and_list(names);
    }
    let more = fill(
        NAMES_MORE_TEMPLATE,
        &[("n", &(names.len() - MAX_NAMES_SHOWN).to_string())],
    );
    let mut shown: Vec<&str> = names[..MAX_NAMES_SHOWN].to_vec();
    shown.push(&more);
    and_list(&shown)
}

/// A counted sentence: `one` when `n` is 1, else `many` with `{n}` filled.
fn counted(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_string()
    } else {
        fill(many, &[("n", &n.to_string())])
    }
}

/// While a read runs: "Reading the export: 1 of 2 files, 40 chats so far".
pub fn reading_line(done: u32, files: u32, chats_so_far: u32) -> String {
    fill(
        if files == 1 {
            READING_ONE_FILE_TEMPLATE
        } else {
            READING_TEMPLATE
        },
        &[
            ("done", &done.to_string()),
            ("files", &files.to_string()),
            ("chats", &chats(u64::from(chats_so_far))),
        ],
    )
}

/// A ready batch's summary: what it holds and from where, then a line for
/// each count that isn't zero, then the batch's warnings.
pub fn batch_lines(batch: &ImportBatch) -> Vec<String> {
    let BatchCounts {
        conversations,
        skipped_empty,
        skipped_unknown,
        duplicates,
        dropped_branches,
        over_limit,
        files_read: _,
        skipped_files,
        cut_short,
    } = batch.counts;
    let mut lines = Vec::new();
    let sources: Vec<&str> = ImportSource::EXPORTS
        .into_iter()
        .filter(|source| batch.candidates.iter().any(|c| c.source == *source))
        .map(ImportSource::label)
        .collect();
    if conversations > 0 && !sources.is_empty() {
        lines.push(fill(
            BATCH_SUMMARY_TEMPLATE,
            &[
                ("chats", &chats(u64::from(conversations))),
                ("sources", &and_list(&sources)),
            ],
        ));
    }
    let counts = [
        (skipped_empty, SKIPPED_EMPTY_ONE, SKIPPED_EMPTY_MANY),
        (skipped_unknown, SKIPPED_UNKNOWN_ONE, SKIPPED_UNKNOWN_MANY),
        (duplicates, DUPLICATES_ONE, DUPLICATES_MANY),
        (
            dropped_branches,
            DROPPED_BRANCHES_ONE,
            DROPPED_BRANCHES_MANY,
        ),
        (over_limit, OVER_LIMIT_ONE, OVER_LIMIT_MANY),
        (cut_short, CUT_CHATS_ONE, CUT_CHATS_MANY),
        (skipped_files, SKIPPED_FILES_ONE, SKIPPED_FILES_MANY),
    ];
    for (n, one, many) in counts {
        if n > 0 {
            lines.push(counted(n, one, many));
        }
    }
    lines.extend(batch.warnings.iter().cloned());
    lines
}

/// An export row's second line: "ChatGPT, 2d, transcript", and
/// ", best effort" after a Grok chat's.
pub fn export_row_detail(candidate: &ImportCandidate, now: EpochMs) -> String {
    let when = format_relative_ms(candidate.updated_at, now, RelativeTimeStyle::Compact);
    let mut line = fill(
        ROW_DETAIL_TEMPLATE,
        &[("label", candidate.source.label()), ("when", &when)],
    );
    if candidate.source == ImportSource::Grok {
        line.push_str(BEST_EFFORT_SUFFIX);
    }
    line
}

/// While Import all runs: "Importing 3 of 100".
pub fn importing_line(done: usize, total: usize) -> String {
    fill(
        IMPORTING_TEMPLATE,
        &[("done", &done.to_string()), ("total", &total.to_string())],
    )
}

/// After an import: "Imported 4 chats from Claude.ai."
pub fn imported_line(n: usize, source: ImportSource) -> String {
    fill(
        IMPORTED_TEMPLATE,
        &[("chats", &chats(count(n))), ("label", source.label())],
    )
}

/// Above **Use as a bruh's memory**.
pub fn memory_found_line(source: ImportSource) -> String {
    fill(MEMORY_FOUND_TEMPLATE, &[("label", source.label())])
}

/// Where an agent scan looked: "Looked in: ~/clawd and ~/openclaw."
pub fn looked_in_line(paths: &[String]) -> String {
    fill(LOOKED_IN_TEMPLATE, &[("list", &and_list(paths))])
}

/// A persona's preview, in order: where its instructions and memory come
/// from, that the memory waits for review, the files left out and why, the
/// identity fields not carried, whether text was cut, and how it starts.
pub fn persona_lines(persona: &PersonaCandidate) -> Vec<String> {
    let names = |pick: &dyn Fn(FileUse) -> bool| -> Vec<&str> {
        persona
            .files
            .iter()
            .filter(|file| pick(file.use_))
            .map(|file| file.name.as_str())
            .collect()
    };
    let mut lines = Vec::new();
    let instructions = names(&|use_| matches!(use_, FileUse::Identity | FileUse::Instructions));
    if !instructions.is_empty() {
        lines.push(fill(
            INSTRUCTIONS_FROM_TEMPLATE,
            &[("files", &and_list(&instructions))],
        ));
    }
    let memory = names(&|use_| use_ == FileUse::Memory);
    if !memory.is_empty() {
        lines.push(fill(MEMORY_FROM_TEMPLATE, &[("files", &and_list(&memory))]));
    }
    if !persona.memory.trim().is_empty() {
        lines.push(MEMORY_WAITS.to_string());
    }
    let not_imported = names(&|use_| {
        use_ == FileUse::Skipped {
            reason: SkipReason::NotImported,
        }
    });
    if !not_imported.is_empty() {
        lines.push(fill(
            NOT_IMPORTED_TEMPLATE,
            &[("files", &first_names(&not_imported))],
        ));
    }
    for file in &persona.files {
        let FileUse::Skipped { reason } = file.use_ else {
            continue;
        };
        let template = match reason {
            SkipReason::NotImported => continue,
            SkipReason::Link => SKIPPED_LINK_TEMPLATE,
            SkipReason::TooLarge => SKIPPED_TOO_LARGE_TEMPLATE,
            SkipReason::NotAFile => SKIPPED_NOT_A_FILE_TEMPLATE,
            SkipReason::Unreadable => SKIPPED_UNREADABLE_TEMPLATE,
        };
        lines.push(fill(template, &[("name", &file.name)]));
    }
    let dropped = &persona.dropped_identity;
    if !dropped.is_empty() {
        let template = if dropped.len() == 1 {
            IDENTITY_DROPPED_ONE
        } else {
            IDENTITY_DROPPED_MANY
        };
        lines.push(fill(template, &[("fields", &and_list(dropped))]));
    }
    match persona.left_out_logs {
        0 => {}
        1 => lines.push(LOGS_LEFT_OUT_ONE.to_string()),
        n => lines.push(fill(LOGS_LEFT_OUT_MANY, &[("n", &n.to_string())])),
    }
    if persona.clipped {
        lines.push(PERSONA_CLIPPED.to_string());
    }
    lines.push(STARTS_READ_ONLY.to_string());
    lines
}

/// After **Propose memory**: "Proposed. Approve it on Scout's Memory tab."
pub fn memory_proposed_line(name: &str) -> String {
    fill(MEMORY_PROPOSED_TEMPLATE, &[("name", name)])
}

/// The placeholder for an attachment whose bytes stay behind.
pub fn attachment_line(name: &str) -> String {
    fill(ATTACHMENT_TEMPLATE, &[("name", name)])
}

/// The heading above an attachment's extracted text.
pub fn attached_line(name: &str) -> String {
    fill(ATTACHED_TEMPLATE, &[("name", name)])
}

/// Where a long text part was cut: "[Cut short: 12 more characters]".
pub fn cut_short_line(more: usize) -> String {
    if more == 1 {
        CUT_SHORT_ONE.to_string()
    } else {
        fill(CUT_SHORT_MANY, &[("n", &more.to_string())])
    }
}

/// Under a list cut to [`super::MAX_ROWS_SHOWN`] rows.
pub fn rows_shown_line(shown: usize, total: usize) -> String {
    fill(
        ROWS_SHOWN_TEMPLATE,
        &[("shown", &shown.to_string()), ("total", &total.to_string())],
    )
}

/// How an import call failed, as either app's HTTP client sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportCallFailure<'a> {
    /// No answer at all.
    Unreachable,
    /// An answer this app could not read.
    Unreadable,
    /// A failure status, with the `error` sentence of its body if it sent
    /// one.
    Answered {
        status: u16,
        detail: Option<&'a str>,
    },
}

/// The longest server sentence an import failure shows.
const MAX_FAILURE_LEN: usize = 512;

/// Older servers return a bare 404 for missing import routes. A missing
/// batch or chat has its own 404 explanation, which takes precedence.
pub fn import_failure_line(failure: ImportCallFailure<'_>) -> String {
    match failure {
        ImportCallFailure::Unreachable => super::IMPORT_UNREACHABLE.to_owned(),
        ImportCallFailure::Unreadable => crate::backup::UNREADABLE_REPLY.to_owned(),
        ImportCallFailure::Answered {
            status: 404,
            detail,
        } if detail.is_none_or(|line| line.trim().is_empty()) => {
            super::IMPORT_UNAVAILABLE.to_owned()
        }
        ImportCallFailure::Answered { status, detail } => detail
            .map(str::trim)
            .filter(|detail| {
                let shown = (400..500).contains(&status)
                    || status == 503
                    || (status == 500 && super::ALL_COPY.contains(detail));
                shown && !detail.is_empty() && detail.len() <= MAX_FAILURE_LEN
            })
            .map_or_else(|| super::IMPORT_FAILED.to_owned(), str::to_owned),
    }
}

#[cfg(test)]
mod tests;
