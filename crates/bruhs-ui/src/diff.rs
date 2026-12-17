//! File changes for the desktop review panel and transcript. Tool input
//! describes a past edit and is never interpreted as a request to read a path.
use bruhs_models::logic::{
    diff::{self, lcs_diff, DiffLine, Hunk, LineKind},
    tools::relative_path,
    transcript::ToolCall,
};
use bruhs_models::{
    logic::review::{classify_path, content_fingerprint, DiffReviewFilter},
    Uuid,
};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub added: bool,
    pub deleted: bool,
    pub is_binary: bool,
    pub hunks: Vec<Hunk>,
}

/// `(start, count)` of the old side from a `@@ -start,count +… @@` header.
pub fn hunk_old_range(header: &str) -> Option<(usize, usize)> {
    let rest = header.strip_prefix("@@ -")?;
    let spec = rest.split(' ').next()?;
    let mut it = spec.split(',');
    let start = it.next()?.parse().ok()?;
    let count = it.next().map_or(1, |c| c.parse().unwrap_or(1));
    Some((start, count))
}

/// Lines of the old file skipped between two consecutive hunks.
pub fn unmodified_gap(prev: Option<&str>, next: &str) -> Option<usize> {
    let (prev_start, prev_count) = hunk_old_range(prev?)?;
    let (next_start, _) = hunk_old_range(next)?;
    let gap = next_start.saturating_sub(prev_start.saturating_add(prev_count));
    (gap > 0).then_some(gap)
}

/// Count only skipped old-side lines. A missing side of an insertion
/// has zero length and the first hunk has no preceding gap.
pub fn gap_label(prev: Option<&str>, next: &str) -> Option<String> {
    let gap = unmodified_gap(prev, next)?;
    Some(format!(
        "{gap} unmodified line{}",
        if gap == 1 { "" } else { "s" }
    ))
}

/// Pair removals with additions within each change block. Both sides share
/// context lines. Indices refer to the unified hunk so search still finds them.
pub fn split_rows(lines: &[DiffLine]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if lines[at].kind == LineKind::Context {
            rows.push((Some(at), Some(at)));
            at += 1;
            continue;
        }
        let mut old = Vec::new();
        let mut new = Vec::new();
        while at < lines.len() && lines[at].kind != LineKind::Context {
            if lines[at].kind == LineKind::Remove {
                old.push(at);
            } else {
                new.push(at);
            }
            at += 1;
        }
        rows.extend(
            (0..old.len().max(new.len())).map(|i| (old.get(i).copied(), new.get(i).copied())),
        );
    }
    rows
}

pub fn working_tree_label(count: usize) -> String {
    match count {
        0 => "Uncommitted changes".into(),
        1 => "Uncommitted, 1 file".into(),
        _ => format!("Uncommitted, {count} files"),
    }
}

/// New-side start line of the first hunk, for "Open in editor".
pub fn first_new_line(file: &DiffFile) -> Option<u32> {
    let header = &file.hunks.first()?.header;
    header
        .split_whitespace()
        .find_map(|part| part.strip_prefix('+'))
        .and_then(|rest| rest.split(',').next())
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| *n > 0)
}

impl DiffFile {
    fn from_file_diff(file: diff::FileDiff) -> Option<Self> {
        let path = file.new_path.clone().or_else(|| file.old_path.clone())?;
        Some(Self {
            path,
            added: file.is_added(),
            deleted: file.is_deleted(),
            is_binary: file.is_binary,
            hunks: file.hunks,
        })
    }

    pub fn additions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .filter(|l| l.kind == LineKind::Add)
            .count()
    }

    pub fn deletions(&self) -> usize {
        self.hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .filter(|l| l.kind == LineKind::Remove)
            .count()
    }
}

/// Shared summary for one loaded file. Reuse it across review actions.
pub struct FileSummary {
    pub fingerprint: String,
    pub additions: usize,
    pub deletions: usize,
}

impl FileSummary {
    pub fn new(file: &DiffFile) -> Self {
        Self {
            fingerprint: file_fingerprint(file),
            additions: file.additions(),
            deletions: file.deletions(),
        }
    }
}
pub fn file_fingerprint(file: &DiffFile) -> String {
    if file.is_binary || file.hunks.is_empty() {
        return format!("snapshot:{}", Uuid::new_v4());
    }
    let status = [u8::from(file.added), u8::from(file.deleted)];
    let parts = file.hunks.iter().flat_map(|hunk| {
        let header = [b"@".as_slice(), hunk.header.as_bytes()];
        header.into_iter().chain(hunk.lines.iter().flat_map(|line| {
            let kind = match line.kind {
                LineKind::Context => b" ",
                LineKind::Add => b"+",
                LineKind::Remove => b"-",
            };
            [kind.as_slice(), line.text.as_bytes()]
        }))
    });
    let hash = content_fingerprint(std::iter::once(status.as_slice()).chain(parts));
    format!("v2:{hash}")
}

pub fn file_matches_filter(path: &str, filter: DiffReviewFilter) -> bool {
    filter == DiffReviewFilter::All || filter.includes(classify_path(path))
}

/// Parse `git diff` output into the panel's files. A file block without
/// any path (malformed input) is dropped.
pub fn parse_unified(text: &str) -> Vec<DiffFile> {
    parse_unified_with_rows(text, |_, _| {})
}

/// Keep original input indices alongside the parsed files for raw patch views.
pub fn parse_unified_with_rows(text: &str, on_row: impl FnMut(usize, &DiffLine)) -> Vec<DiffFile> {
    diff::parse_unified_with_rows(text, on_row)
        .into_iter()
        .filter_map(DiffFile::from_file_diff)
        .collect()
}

/// `(additions, deletions)` across files.
pub fn diff_totals<'a>(files: impl IntoIterator<Item = &'a DiffFile>) -> (usize, usize) {
    files.into_iter().fold((0, 0), |(add, del), file| {
        (add + file.additions(), del + file.deletions())
    })
}

fn for_each_edit(
    calls: &[ToolCall],
    root: Option<&str>,
    mut push: impl FnMut(String, bool, &str, &str),
) {
    for call in calls {
        if call.output.is_none() || call.is_error {
            continue;
        }
        let field = |k: &str| call.input.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let raw_path = if field("file_path").is_empty() {
            field("notebook_path")
        } else {
            field("file_path")
        };
        if raw_path.is_empty() {
            continue;
        }
        let path = relative_path(raw_path, root);
        match call.tool.as_str() {
            "Write" => {
                let content = field("content");
                push(path, true, "", content);
            }
            "Edit" | "MultiEdit" | "NotebookEdit" => {
                if let Some(edits) = call.input.get("edits").and_then(|v| v.as_array()) {
                    for e in edits {
                        let old = e.get("old_string").and_then(|v| v.as_str()).unwrap_or("");
                        let new = e.get("new_string").and_then(|v| v.as_str()).unwrap_or("");
                        push(path.clone(), false, old, new);
                    }
                } else if !field("old_string").is_empty() || !field("new_string").is_empty() {
                    push(path, false, field("old_string"), field("new_string"));
                } else if !field("new_source").is_empty() {
                    push(path, false, "", field("new_source"));
                }
            }
            _ => {}
        }
    }
}

/// Successful tools that contribute a hunk, including an empty file write.
pub fn changes_file(call: &ToolCall) -> bool {
    let mut changed = false;
    for_each_edit(std::slice::from_ref(call), None, |_, _, _, _| {
        changed = true
    });
    changed
}

/// One file touched by Edit/Write calls in a turn, with aggregate stats.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChangedFile {
    pub path: String,
    pub added: bool,
    pub additions: usize,
    pub deletions: usize,
}

/// Files touched by successful Edit/Write calls, first-seen order, with the
/// same line stats the diff panel shows.
pub fn changed_files(tool_calls: &[ToolCall], root: Option<&str>) -> Vec<ChangedFile> {
    changed_files_from_tool_calls(tool_calls, root)
        .into_iter()
        .map(|file| ChangedFile {
            additions: file.additions(),
            deletions: file.deletions(),
            path: file.path,
            added: file.added,
        })
        .collect()
}

/// Number of file rows in a partially expanded reply.
pub const FILE_PREVIEW: usize = 2;

/// Determine which turns to offer without building their line diffs.
pub fn changed_file_count(calls: &[ToolCall], root: Option<&str>) -> usize {
    let mut paths = HashSet::new();
    for_each_edit(calls, root, |path, _, _, _| {
        paths.insert(path);
    });
    paths.len()
}

/// Group successful edits by file, retaining tool order and one hunk per edit.
pub fn changed_files_from_tool_calls(calls: &[ToolCall], root: Option<&str>) -> Vec<DiffFile> {
    let mut files: Vec<DiffFile> = Vec::new();
    for_each_edit(
        calls,
        root,
        |path: String, added: bool, old: &str, new: &str| {
            let hunk_index = files
                .iter()
                .find(|f| f.path == path)
                .map_or(0, |f| f.hunks.len());
            let hunk = Hunk {
                header: format!("@@ edit {} @@", hunk_index + 1),
                lines: lcs_diff(old, new),
            };
            if let Some(f) = files.iter_mut().find(|f| f.path == path) {
                f.added |= added;
                f.hunks.push(hunk);
            } else {
                files.push(DiffFile {
                    path,
                    added,
                    deleted: false,
                    is_binary: false,
                    hunks: vec![hunk],
                });
            }
        },
    );
    files
}

/// Use the same one-line, Unicode-safe scope label in the transcript and picker.
pub fn turn_label(prompt: &str) -> String {
    let mut line = prompt.trim().lines().next().unwrap_or("").trim().chars();
    let label: String = line.by_ref().take(30).collect();
    let suffix = if line.next().is_some() { "…" } else { "" };
    format!("Turn: {label}{suffix}")
}

/// Recompare the two sides of an agent edit using whitespace-free keys. Keep
/// the original display text and line numbers of every substantive change.
pub fn ignore_whitespace(files: &mut Vec<DiffFile>) {
    for file in files.iter_mut() {
        if file.added || file.deleted || file.is_binary {
            continue;
        }
        file.hunks.retain_mut(|hunk| {
            let old: Vec<_> = hunk.lines.iter().filter(|l| l.old_no.is_some()).collect();
            let new: Vec<_> = hunk.lines.iter().filter(|l| l.new_no.is_some()).collect();
            let keys = |rows: &[&DiffLine]| {
                rows.iter().fold(String::new(), |mut text, row| {
                    text.extend(row.text.chars().filter(|c| !c.is_whitespace()));
                    text.push('\n');
                    text
                })
            };
            let mut lines = lcs_diff(&keys(&old), &keys(&new));
            for line in &mut lines {
                if let Some(original) = line
                    .new_no
                    .map(|n| new[n - 1])
                    .or_else(|| line.old_no.map(|n| old[n - 1]))
                {
                    line.text.clone_from(&original.text);
                }
            }
            hunk.lines = lines;
            hunk.lines.iter().any(|l| l.kind != LineKind::Context)
        });
    }
    files.retain(|f| f.added || f.deleted || f.is_binary || !f.hunks.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_gap_labels_use_old_side_and_skip_adjacent_or_overlapping_hunks() {
        let prev = Some("@@ -8,2 +15,50 @@");
        assert_eq!(
            gap_label(prev, "@@ -11 +66 @@").as_deref(),
            Some("1 unmodified line")
        );
        assert_eq!(
            gap_label(prev, "@@ -22 +77 @@").as_deref(),
            Some("12 unmodified lines")
        );
        assert_eq!(gap_label(prev, "@@ -10 +65 @@"), None);
        assert_eq!(gap_label(prev, "@@ -9 +65 @@"), None);
        assert_eq!(gap_label(None, "@@ -10 +65 @@"), None);
        assert_eq!(gap_label(prev, "@@ edit 2 @@"), None);
        assert_eq!(hunk_old_range("@@ -0,0 +1 @@"), Some((0, 0)));
        let huge = format!("@@ -{},2 +1 @@", usize::MAX);
        assert_eq!(gap_label(Some(&huge), "@@ -9 +2 @@"), None);
    }

    #[test]
    fn diff_split_keeps_context_and_both_unpaired_sides() {
        let files = parse_unified(
            "diff --git a/file b/file\n@@ -1,4 +1,4 @@\n-a\n-b\n+c\n same\n-d\n+e\n+f\n",
        );
        let lines = &files[0].hunks[0].lines;
        assert_eq!(
            split_rows(lines),
            [
                (Some(0), Some(2)),
                (Some(1), None),
                (Some(3), Some(3)),
                (Some(4), Some(5)),
                (None, Some(6)),
            ]
        );
        assert_eq!(working_tree_label(0), "Uncommitted changes");
        assert_eq!(working_tree_label(1), "Uncommitted, 1 file");
        assert_eq!(working_tree_label(2), "Uncommitted, 2 files");
    }
}
