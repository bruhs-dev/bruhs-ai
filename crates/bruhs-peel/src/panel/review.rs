use super::{code, patch_code, Action, Event, Item, Panel, Rows};
mod find;
use bruhs_models::logic::{
    diff::LineKind,
    review::{review_scope_key, set_viewed, viewed_state, DiffReviewFilter as Filter, ViewedState},
};
use bruhs_ui::diff::{
    changed_files_from_tool_calls, file_matches_filter, ignore_whitespace, parse_unified_with_rows,
    DiffFile, FileSummary,
};
pub(crate) use find::Find;
use peel::{RowCommand, TextAction, TextBuffer, TextStyle};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fmt::Write, sync::Arc};

type Columns = [Option<usize>; 2];
pub(super) type FileLinks = std::rc::Rc<[TextAction<Action>]>;

pub(super) struct Header {
    pub(super) line: usize,
    file: u64,
    path: std::ops::Range<usize>,
}

impl Header {
    pub(super) fn render(
        self,
        buffer: &mut TextBuffer,
        line: &str,
        style: TextStyle,
    ) -> TextAction<Action> {
        buffer.push_styled(&line[..self.path.start], style);
        let start = buffer.snapshot().utf16_len();
        let path = &line[self.path.clone()];
        buffer.push_styled(
            path,
            TextStyle {
                underline: true,
                ..style
            },
        );
        let end = buffer.snapshot().utf16_len();
        buffer.push_styled(&line[self.path.end..], style);
        TextAction::new(
            start..end,
            format!("Open {path} in editor"),
            Action::Panel(Event::Review(self.file, "open-editor")),
        )
    }
}

#[derive(Default)]
struct Content {
    body: String,
    columns: Vec<Columns>,
    gaps: Vec<usize>,
    pairs: Vec<usize>,
}

impl Content {
    fn from_hunks(file: &DiffFile, split: bool) -> Self {
        let mut out = Self::default();
        if file.is_binary {
            out.body.push_str("Binary file\n");
            out.columns.push([None, None]);
            return out;
        }
        let mut previous = None;
        for hunk in &file.hunks {
            if let Some(label) = bruhs_ui::diff::gap_label(previous, &hunk.header) {
                out.gaps.push(out.columns.len());
                out.columns.push([None, None]);
                let _ = writeln!(out.body, "{label}");
            }
            previous = Some(hunk.header.as_str());
            if !hunk.header.starts_with("@@ -") {
                let _ = writeln!(out.body, "{}", hunk.header);
                out.columns.push([None, None]);
            }
            let start = out.columns.len();
            let mut append = |i: Option<usize>| {
                let Some(i) = i else {
                    out.columns.push([None, None]);
                    out.body.push('\n');
                    return;
                };
                let line = &hunk.lines[i];
                out.columns.push([line.old_no, line.new_no]);
                out.body.push(match line.kind {
                    LineKind::Context => ' ',
                    LineKind::Add => '+',
                    LineKind::Remove => '-',
                });
                out.body.push_str(&line.text);
                out.body.push('\n');
            };
            if split {
                for (row, (old, new)) in bruhs_ui::diff::split_rows(&hunk.lines)
                    .into_iter()
                    .enumerate()
                {
                    out.pairs.push(start + 2 * row);
                    append(old);
                    append(new);
                }
            } else {
                for i in 0..hunk.lines.len() {
                    append(Some(i));
                }
            }
        }
        out
    }
}

struct File {
    path: String,
    line: Option<u32>,
    badge: char,
    summary: FileSummary,
    review: Content,
    raw: Option<Content>,
}

impl File {
    fn new(file: DiffFile, raw: Option<(&str, Vec<Columns>)>, split: bool) -> Self {
        let summary = FileSummary::new(&file);
        let line = bruhs_ui::diff::first_new_line(&file);
        let mut raw = raw.map(|(body, columns)| Content {
            body: body.to_owned(),
            columns,
            gaps: Vec::new(),
            pairs: Vec::new(),
        });
        let review =
            if raw.is_some() && !file.is_binary && file.hunks.iter().all(|h| h.lines.is_empty()) {
                raw.take().unwrap_or_default()
            } else {
                Content::from_hunks(&file, split)
            };
        Self {
            path: file.path,
            line,
            badge: if file.added {
                'A'
            } else if file.deleted {
                'D'
            } else {
                'M'
            },
            summary,
            review,
            raw,
        }
    }
}

pub(crate) struct Patch {
    key: String,
    working_count: Option<usize>,
    files: Vec<File>,
    note: String,
    fallback: String,
}

impl Patch {
    pub(super) fn scope(root: &str, prompt: Option<&str>) -> String {
        let scope = prompt.map_or_else(|| "uncommitted".into(), |text| format!("turn:{text}"));
        format!("{:x}", Sha256::digest(review_scope_key(root, &scope)))
    }

    pub(super) fn turn(
        key: String,
        message: &crate::snapshot::StoredMessage,
        root: Option<&str>,
        hide: bool,
        split: bool,
    ) -> Self {
        let mut files = changed_files_from_tool_calls(message.edits(), root);
        if hide {
            ignore_whitespace(&mut files);
        }
        Self {
            key,
            working_count: None,
            files: files
                .into_iter()
                .map(|file| File::new(file, None, split))
                .collect(),
            note: "No file changes in this turn".into(),
            fallback: String::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn working(root: &str, body: String, count: usize, truncated: bool) -> Self {
        Self::working_layout(root, body, count, truncated, false)
    }

    pub(super) fn working_layout(
        root: &str,
        body: String,
        count: usize,
        truncated: bool,
        split: bool,
    ) -> Self {
        let note = if truncated {
            "Diff truncated because the working tree is large.".into()
        } else if count == 0 && body.is_empty() {
            "No changes in the working tree".into()
        } else {
            format!("Uncommitted, {count} files")
        };
        let mut files = Vec::new();
        if !truncated && body.starts_with("diff --git ") {
            let starts =
                std::iter::once(0).chain(body.match_indices("\ndiff --git ").map(|(i, _)| i + 1));
            let ends = starts.clone().skip(1).chain(std::iter::once(body.len()));
            for (start, end) in starts.zip(ends) {
                let block = &body[start..end];
                let mut columns = vec![[None, None]; block.lines().count()];
                let Some(file) = parse_unified_with_rows(block, |index, row| {
                    columns[index] = [row.old_no, row.new_no];
                })
                .pop() else {
                    files.clear();
                    break;
                };
                files.push(File::new(file, Some((block, columns)), split));
            }
        }
        let fallback = if files.is_empty() {
            body
        } else {
            String::new()
        };
        Self {
            key: Self::scope(root, None),
            working_count: Some(count),
            files,
            note,
            fallback,
        }
    }
}

#[derive(Default)]
pub(super) struct Changes {
    patch: Option<Arc<Patch>>,
    pub(super) links: FileLinks,
    pub(super) find: find::Search,
    offsets: Vec<(u64, usize)>,
    first: u64,
    pub(super) active: u64,
    exceptions: HashSet<String>,
    raw_files: HashSet<u64>,
    pub(super) filter: Filter,
    pub(super) viewed: usize,
    pub(super) totals: String,
    pub(super) expand: bool,
}

impl Changes {
    pub(super) fn clear(&mut self, keep_find: bool) {
        self.patch = None;
        self.links = FileLinks::default();
        self.raw_files.clear();
        self.offsets.clear();
        self.find.reset(keep_find);
    }

    pub(super) fn clear_folds(&mut self) {
        self.exceptions.clear();
    }

    pub(super) fn available(&self) -> bool {
        self.patch.as_ref().is_some_and(|p| !p.files.is_empty())
    }

    pub(super) fn target(&self, id: u64) -> Option<(&str, Option<u32>)> {
        self.files()
            .find(|(key, _)| *key == id)
            .map(|(_, file)| (file.path.as_str(), file.line))
    }

    fn content<'a>(&self, id: u64, file: &'a File) -> &'a Content {
        if self.raw_files.contains(&id) {
            if let Some(raw) = &file.raw {
                return raw;
            }
        }
        &file.review
    }

    fn files(&self) -> impl Iterator<Item = (u64, &File)> {
        self.patch
            .iter()
            .flat_map(|p| p.files.iter())
            .enumerate()
            .filter(|(_, file)| file_matches_filter(&file.path, self.filter))
            .map(|(i, file)| (self.first + i as u64, file))
    }
}

impl Panel {
    pub(super) fn patch_loaded(&mut self, patch: Arc<Patch>) {
        self.busy = false;
        if let Some(count) = patch.working_count {
            self.review.label = bruhs_ui::diff::working_tree_label(count);
        }
        self.changes.first = self.serial + 1;
        self.serial += patch.files.len() as u64;
        self.changes.raw_files.clear();
        self.changes.patch = Some(patch);
        self.changes.search();
        self.render_patch();
    }

    pub(super) fn filter_files(&mut self, filter: Filter) {
        if self.changes.available() && self.changes.filter != filter {
            self.changes.filter = filter;
            self.changes.search();
            self.render_patch();
        }
    }

    fn folded(&self, path: &str) -> bool {
        self.collapsed ^ self.changes.exceptions.contains(path)
    }

    fn fold(&mut self, path: String, fold: bool) {
        if fold != self.collapsed {
            self.changes.exceptions.insert(path);
        } else {
            self.changes.exceptions.remove(&path);
        }
    }

    pub(super) fn fold_all(&mut self) -> bool {
        if !self.changes.available() || self.rows.items().is_empty() {
            return false;
        }
        let collapse = !self.changes.expand;
        let old = self.collapsed;
        if self.changes.filter == Filter::All {
            self.collapsed = collapse;
            self.changes.clear_folds();
        } else {
            let paths: Vec<_> = self.changes.files().map(|(_, f)| f.path.clone()).collect();
            for path in paths {
                self.fold(path, collapse);
            }
        }
        self.render_patch();
        self.collapsed != old
    }

    pub(super) fn review_file(&mut self, id: u64, command: &str) -> bool {
        let Some(patch) = &self.changes.patch else {
            return false;
        };
        let Some((_, file)) = self.changes.files().find(|(key, _)| *key == id) else {
            return false;
        };
        let path = file.path.clone();
        let hash = &file.summary.fingerprint;
        let folded = self.folded(&path);
        let (fold, save) = match command {
            "raw" | "source" if file.raw.is_some() => {
                if command == "raw" {
                    self.changes.raw_files.insert(id);
                } else {
                    self.changes.raw_files.remove(&id);
                }
                self.changes.remap_search();
                (false, false)
            }
            "view" | "unview" => {
                let mark = command == "view";
                set_viewed(
                    Arc::make_mut(&mut self.viewed),
                    &patch.key,
                    &path,
                    hash,
                    mark,
                );
                (mark, true)
            }
            "toggle-fold" => (!folded, false),
            "collapse" => (true, false),
            "expand" => (false, false),
            _ => return false,
        };
        self.changes.active = id;
        self.fold(path, fold);
        self.render_patch();
        save
    }

    fn render_patch(&mut self) {
        self.expand_match();
        let Some(patch) = &self.changes.patch else {
            return;
        };
        if patch.files.is_empty() {
            self.note.clone_from(&patch.note);
            self.changes.links = FileLinks::default();
            self.document = (!patch.fallback.is_empty()).then(|| code(&patch.fallback));
            return;
        }
        let mut body = String::new();
        let mut rows = Vec::new();
        let mut offsets = Vec::new();
        let mut scalars = 0;
        let mut columns = Vec::new();
        let mut gaps = Vec::new();
        let mut pairs = Vec::new();
        let mut headers = Vec::new();
        let (mut add, mut del, mut viewed) = (0, 0, 0);
        let mut expand = true;
        let single = self.changes.files().nth(1).is_none();
        for (id, file) in self.changes.files() {
            let path = &file.path;
            let summary = &file.summary;
            let folded = self.folded(path);
            expand &= folded;
            let mark = viewed_state(&self.viewed, &patch.key, path, &summary.fingerprint);
            let status = match mark {
                ViewedState::Viewed => {
                    viewed += 1;
                    "Viewed"
                }
                ViewedState::Changed => "Changed",
                ViewedState::Unseen => "",
            };
            add += summary.additions;
            del += summary.deletions;
            let mut commands = vec![
                RowCommand {
                    key: "open-with",
                    label: "Open with…".into(),
                },
                RowCommand {
                    key: "open-editor",
                    label: "Open in editor".into(),
                },
                if mark == ViewedState::Viewed {
                    RowCommand {
                        key: "unview",
                        label: "Mark unviewed".into(),
                    }
                } else {
                    RowCommand {
                        key: "view",
                        label: "Mark viewed".into(),
                    }
                },
                if folded {
                    RowCommand {
                        key: "expand",
                        label: "Expand".into(),
                    }
                } else {
                    RowCommand {
                        key: "collapse",
                        label: "Collapse".into(),
                    }
                },
            ];
            if file.raw.is_some() {
                commands.push(if self.changes.raw_files.contains(&id) {
                    RowCommand {
                        key: "source",
                        label: "Show changes".into(),
                    }
                } else {
                    RowCommand {
                        key: "raw",
                        label: "Show raw patch".into(),
                    }
                });
            }
            let arrow = if folded { "›" } else { "⌄" };
            let changed = if mark == ViewedState::Changed {
                "Changed  "
            } else {
                ""
            };
            let counts = format!("+{} −{}", summary.additions, summary.deletions);
            rows.push(
                Item::new(id, path.as_str())
                    .checked(mark == ViewedState::Viewed)
                    .leading(format!("{changed}{arrow}  {}", file.badge))
                    .trailing(counts.as_str())
                    .context_menu(commands),
            );
            let header = body.len();
            if !single {
                let _ = write!(body, "{}  ", file.badge);
                if !path.is_empty() && !path.chars().any(char::is_control) {
                    let start = body.len() - header;
                    headers.push(Header {
                        line: columns.len(),
                        file: id,
                        path: start..start + path.len(),
                    });
                }
                columns.resize(columns.len() + 1 + path.matches('\n').count(), [None, None]);
                let _ = write!(body, "{path}  {counts}");
                if !status.is_empty() {
                    body.push(' ');
                    body.push_str(status);
                }
                body.push('\n');
            }
            scalars += body[header..].chars().count();
            if !folded {
                offsets.push((id, scalars));
                let content = self.changes.content(id, file);
                scalars += content.body.chars().count();
                body.push_str(&content.body);
                gaps.extend(content.gaps.iter().map(|line| columns.len() + line));
                pairs.extend(content.pairs.iter().map(|line| columns.len() + line));
                columns.extend_from_slice(&content.columns);
            }
        }
        self.changes.offsets = offsets;
        self.changes.viewed = viewed;
        self.changes.expand = expand && !rows.is_empty();
        self.changes.totals = format!("+{add} −{del}");
        self.note = match rows.len() {
            0 => self.changes.filter.empty_label().into(),
            n => format!(
                "{n} changed file{}  {}",
                if n == 1 { "" } else { "s" },
                self.changes.totals
            ),
        };
        let colors = self.diff_colors();
        let desktop = crate::appearance::Desktop::current();
        self.rows = Rows::new(rows)
            .expect("unique file ids")
            .with_cells(
                if cfg!(target_os = "macos") { 30 } else { 40 },
                move |item, _| {
                    let _theme = desktop.enter();
                    super::view::patch::file_cell(item, colors)
                },
            )
            .with_plain_checks();
        let (document, links) = patch_code(&body, &columns, &gaps, headers, colors, &pairs);
        self.changes.links = links;
        self.document = (!self.rows.items().is_empty()).then_some(document);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_turn_diff_working_filters_count_visible_edits_and_remember_marks() {
        let load = |result: &str| {
            let mut body = String::new();
            for (path, value) in [
                ("src/contest.rs", "winner"),
                ("src/contest_tests.rs", result),
                ("tests/fixtures/rules.md", "sample"),
                ("generated/result.rs", "output"),
            ] {
                writeln!(
                    body,
                    "diff --git a/{path} b/{path}\n@@ -1 +1 @@\n-old\n+{value}"
                )
                .unwrap();
            }
            Arc::new(Patch::working("/league", body, 4, false))
        };
        let mut panel = Panel::default();
        panel.patch_loaded(load("draw"));
        let all = panel.rows.items();
        assert_eq!(all.len(), 4);
        assert_eq!(panel.changes.totals, "+4 −4");
        let fixture = all[2].id;
        assert!(panel.review_file(fixture, "view"));

        panel.filter_files(Filter::Tests);
        let [test] = panel.rows.items() else {
            panic!("expected only the Rust test module");
        };
        assert_eq!(&*test.label, "src/contest_tests.rs");
        let id = test.id;
        assert_eq!(panel.changes.totals, "+1 −1");
        assert_eq!(panel.changes.viewed, 0);
        assert!(!panel.review_file(fixture, "unview"));
        assert!(panel.review_file(id, "view"));

        panel.filter_files(Filter::Code);
        assert_eq!(panel.rows.items().len(), 1);
        assert_eq!(&*panel.rows.items()[0].label, "src/contest.rs");
        assert_eq!(panel.changes.viewed, 0);
        panel.filter_files(Filter::Docs);
        assert_eq!(panel.note, "No doc changes.");
        assert!(panel.rows.items().is_empty());
        assert!(panel.document.is_none());
        assert_eq!(panel.changes.totals, "+0 −0");

        panel.filter_files(Filter::All);
        assert_eq!(panel.rows.items().len(), 4);
        assert_eq!(panel.changes.viewed, 2);
        assert_eq!(panel.changes.totals, "+4 −4");
        panel.patch_loaded(load("draw"));
        assert_eq!(panel.changes.viewed, 2);
        panel.patch_loaded(load("tie"));
        assert_eq!(panel.changes.viewed, 1);
        panel.filter_files(Filter::Tests);
        assert_eq!(panel.changes.viewed, 0);
        assert!(panel.rows.items()[0].primary_text().contains("Changed"));
    }

    #[test]
    fn panel_turn_diff_git_review_uses_source_rows_and_counts_skipped_lines() {
        let source = concat!(
            "diff --git a/demo.rs b/demo.rs\n--- a/demo.rs\n+++ b/demo.rs\n",
            "@@ -1,2 +1,3 @@ function\n unchanged\n-old\n+new\n+extra\n",
            "@@ -4 +5 @@ function\n-before\n+after 🍊\n",
            "@@ -18 +19 @@\n shared\n"
        );
        let mut panel = Panel::default();
        panel.patch_loaded(Arc::new(Patch::working("/repo", source.into(), 1, false)));
        assert_eq!(panel.review.label, "Uncommitted, 1 file");
        let doc = panel.document.as_ref().expect("working tree");
        assert_eq!(&*doc.line_numbers().unwrap().dividers, &[4, 7]);
        assert_eq!(
            doc.text(),
            concat!(
                " unchanged\n-old\n+new\n+extra\n1 unmodified line\n",
                "-before\n+after 🍊\n13 unmodified lines\n shared\n"
            )
        );
        let lines = &doc.line_numbers().expect("coordinates").lines;
        assert_eq!(lines.len(), 9);
        assert_eq!(lines[4].columns, [None, None]);
        assert_eq!(lines[6].columns, [None, Some(5)]);
        assert_eq!(lines[7].columns, [None, None]);
        assert_eq!(lines[8].columns, [Some(18), Some(19)]);
    }

    #[test]
    fn panel_turn_diff_git_headers_are_not_edits_even_when_source_looks_like_a_header() {
        let patch = "diff --git a/🍊.rs b/🍊.rs\n--- a/🍊.rs\n+++ b/🍊.rs\n@@ -28,2 +35,2 @@ demo\n context\n--- a/old\n\\ No newline at end of file\n+++ b/new\n\\ No newline at end of file\n";
        let mut panel = Panel::default();
        panel.patch_loaded(Arc::new(Patch::working("/repo", patch.into(), 1, false)));
        let doc = panel.document.as_ref().expect("source");
        assert_eq!(doc.text(), " context\n--- a/old\n+++ b/new\n");
        let rows = &doc.line_numbers().unwrap().lines;
        assert_eq!(rows[1].columns, [Some(29), None]);
        assert_eq!(rows[2].columns, [None, Some(36)]);
        for line in ["--- a/old", "+++ b/new"] {
            let start = doc.text().find(line).unwrap();
            assert!(doc
                .runs()
                .iter()
                .any(|r| r.bytes.contains(&start) && r.style.background.is_some()));
        }
        let id = panel.rows.items()[0].id;
        assert!(!panel.review_file(id, "raw"));
        let doc = panel.document.as_ref().expect("git patch");
        let text = doc.text();
        assert_eq!(text, patch);
        let shaded = |line: &str| {
            let start = text.find(line).expect("visible row");
            doc.runs()
                .iter()
                .any(|r| r.bytes.contains(&start) && r.style.background.is_some())
        };
        assert!(
            !shaded("--- a/🍊.rs") && !shaded("+++ b/🍊.rs"),
            "metadata is not an edit"
        );
        assert!(shaded("--- a/old") && shaded("+++ b/new"));
        let nums = doc.line_numbers().expect("source coordinates");
        assert!(nums.look.marker_gap > 0. && nums.look.centered && nums.look.fill_edges);
        assert!(nums.look.closing_rule.is_some());
        assert_eq!(nums.lines[4].columns, [Some(28), Some(35)]);
        assert_eq!(nums.lines[5].columns, [Some(29), None]);
        assert_eq!(nums.lines[6].columns, [None, None]);
        assert_eq!(nums.lines[7].columns, [None, Some(36)]);
        assert_eq!(
            nums.lines[7].utf16,
            text[..text.find("+++ b/new").expect("addition")]
                .encode_utf16()
                .count()
        );
        assert!(panel.fold_all());
        assert!(panel
            .document
            .as_ref()
            .expect("header")
            .line_numbers()
            .is_none());
    }

    #[test]
    fn panel_split_diff_keeps_each_sign_clear_of_its_line_number() {
        let source = "diff --git a/demo.rs b/demo.rs\n--- a/demo.rs\n+++ b/demo.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let marker_gap = |split| {
            let mut panel = Panel::default();
            panel.patch_loaded(Arc::new(Patch::working_layout(
                "/repo",
                source.into(),
                1,
                false,
                split,
            )));
            let doc = panel.document.expect("working tree");
            let numbers = doc.line_numbers().expect("coordinates");
            assert_eq!(numbers.lines.iter().any(|line| line.side.is_some()), split);
            numbers.look.marker_gap
        };
        assert!(marker_gap(false) > 0.);
        assert!(
            marker_gap(true) <= 0.,
            "a split sign moved onto its line number"
        );
    }

    #[test]
    fn panel_turn_diff_raw_patch_is_per_file_and_resets_on_refresh() {
        let mut panel = Panel::default();
        let a = "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n-a\n+A\n";
        let b = "diff --git a/b.md b/b.md\n@@ -8 +9 @@\n-b\n+B\n";
        let load = || Arc::new(Patch::working("/repo", format!("{a}{b}"), 2, false));
        panel.patch_loaded(load());
        let id = panel.rows.items()[0].id;
        assert!(!panel.review_file(id, "raw"));
        let doc = panel.document.as_ref().unwrap().text();
        assert!(doc.contains(a) && !doc.contains(b) && doc.contains("-b\n+B\n"));
        panel.filter_files(Filter::Docs);
        assert!(!panel.document.as_ref().unwrap().text().contains(a));
        panel.filter_files(Filter::All);
        assert!(panel.document.as_ref().unwrap().text().contains(a));
        panel.patch_loaded(load());
        assert!(!panel.review_file(id, "raw"));
        assert!(!panel
            .document
            .as_ref()
            .unwrap()
            .text()
            .contains("diff --git"));
        assert_eq!(panel.changes.viewed, 0);
        let mode = "diff --git a/a.rs b/a.rs\nold mode 100644\nnew mode 100755\n";
        panel.patch_loaded(Arc::new(Patch::working("/repo", mode.into(), 1, false)));
        assert_eq!(panel.document.as_ref().unwrap().text(), mode);
    }

    #[test]
    fn panel_turn_diff_never_marks_partial_patches_and_invalidates_binary_marks() {
        let mut panel = Panel::default();
        let binary = "diff --git a/a.png b/a.png\nBinary files a/a.png and b/a.png differ\n";
        for (body, truncated) in [(binary, true), ("unrecognized patch", false)] {
            panel.patch_loaded(Arc::new(Patch::working("/repo", body.into(), 1, truncated)));
            assert!(!panel.changes.available());
            assert_eq!(panel.document.as_ref().expect("raw patch").text(), body);
        }
        let load = || Arc::new(Patch::working("/repo", binary.into(), 1, false));
        panel.patch_loaded(load());
        let id = panel.rows.items()[0].id;
        assert!(panel.review_file(id, "view"));
        assert_eq!(panel.changes.viewed, 1);
        panel.patch_loaded(load());
        assert!(!panel.review_file(id, "unview"));
        assert_eq!(panel.changes.viewed, 0);
        assert!(panel.rows.items()[0].primary_text().contains("Changed"));
        assert!(panel
            .document
            .as_ref()
            .expect("folded entry")
            .text()
            .is_empty());
        panel.review_file(panel.rows.items()[0].id, "expand");
        assert_eq!(panel.document.as_ref().unwrap().text(), "Binary file\n");
        assert!(!panel.review_file(panel.rows.items()[0].id, "raw"));
        assert_eq!(
            panel.document.as_ref().expect("binary entry").text(),
            binary
        );
    }
}
