// Explicit imports: `super::*` would pull in gpui's `test` macro.
use super::{
    changed_files_from_tool_calls, diff_totals, file_matches_filter, find_in_diff_files,
    first_new_line, hunk_old_range, lcs_diff, parse_unified, relative_path, split_path,
    turn_files_from_messages, unmodified_gap, DiffScope, LineKind,
};
use crate::views::chat::{DesktopToolCall, Message, MessageRole, TurnState};
use bruhs_models::logic::review::{review_scope_key, DiffReviewFilter};
use serde_json::json;

#[test]
fn borrowed_review_preserves_file_order_counts_and_filtering() {
    let loaded = super::LoadedDiff::new(parse_unified(RAW));
    let book = super::ViewedBook::default();
    let all = loaded.rows(DiffReviewFilter::All, &book, "scope");
    assert_eq!(all.len(), loaded.files.len());
    for (row, file) in all.iter().zip(&loaded.files) {
        assert!(std::ptr::eq(row.file, file));
        assert_eq!(row.summary.additions, file.additions());
        assert_eq!(row.summary.deletions, file.deletions());
    }
    let filtered = loaded.rows(DiffReviewFilter::Code, &book, "scope");
    assert!(std::ptr::eq(filtered[0].summary, all[0].summary));
    assert!(loaded
        .rows(DiffReviewFilter::Tests, &book, "scope")
        .is_empty());
}

#[test]
fn viewed_identity_covers_direction_position_status_and_version() {
    let mut file =
        parse_unified("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-alpha\n+alpha\n")
            .remove(0);
    let original = super::file_fingerprint(&file);
    file.hunks[0].lines.reverse();
    assert_ne!(original, super::file_fingerprint(&file));
    file.hunks[0].lines.reverse();
    file.hunks[0].header = "@@ -3 +3 @@".into();
    assert_ne!(original, super::file_fingerprint(&file));
    file.hunks[0].header = "@@ -1 +1 @@".into();
    assert_eq!(original, super::file_fingerprint(&file));
    file.added = true;
    assert_ne!(original, super::file_fingerprint(&file));
    file.added = false;
    file.deleted = true;
    assert_ne!(original, super::file_fingerprint(&file));
    assert!(original.starts_with("v2:"));
}

#[gpui::test]
fn refresh_keeps_only_marks_with_matching_diff_content(cx: &mut gpui::TestAppContext) {
    use super::ViewedState::{Changed, Viewed};
    use gpui::AppContext as _;
    let panel = cx.new(super::DiffPanelView::new);
    panel.update(cx, |panel, cx| {
        let original = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -0,0 +1 @@\n+alpha\n";
        let binary = "diff --git a/f b/f\nBinary files a/f and b/f differ\n";
        let mode_only = "diff --git a/f b/f\nold mode 100644\nnew mode 100755\n";
        for (before, after, expected) in [
            (original, original.to_string(), Viewed),
            (
                original,
                original
                    .replace("+alpha", "-alpha")
                    .replace("-0,0 +1", "-1 +0,0"),
                Changed,
            ),
            (original, original.replace("-0,0 +1", "-9,0 +10"), Changed),
            (binary, binary.to_string(), Changed),
            (mode_only, mode_only.to_string(), Changed),
        ] {
            panel.set_diff_text_for_test(before, cx);
            let fingerprint = panel.review_rows()[0].summary.fingerprint.clone();
            panel.set_file_viewed("f", &fingerprint, true, cx);
            assert_eq!(panel.review_rows()[0].mark, Viewed);
            panel.set_diff_text_for_test(&after, cx);
            assert_eq!(panel.review_rows()[0].mark, expected);
        }
    });
}

#[gpui::test]
fn switching_projects_invalidates_a_pending_refresh(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let panel = cx.new(super::DiffPanelView::new);
    panel.update(cx, |panel, cx| {
        panel.set_project(Some("/first".into()), cx);
        panel.loading = true;
        let pending = panel.generation;
        panel.set_project(Some("/second".into()), cx);
        assert_ne!(panel.generation, pending);
        assert!(!panel.loading);
    });
}

#[gpui::test]
fn only_folding_all_files_changes_the_default(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let panel = cx.new(super::DiffPanelView::new);
    panel.update(cx, |panel, cx| {
        panel.set_diff_text_for_test(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-a\n+b\n",
            cx,
        );
        panel.set_review_filter(DiffReviewFilter::Code, cx);
        panel.toggle_reviewed_fold(cx);
        assert!(panel.is_collapsed("a.rs"));
        assert!(!panel.prefs.collapsed);
        panel.set_review_filter(DiffReviewFilter::All, cx);
        panel.toggle_reviewed_fold(cx);
        assert!(!panel.is_collapsed("a.rs"));
        panel.toggle_reviewed_fold(cx);
        assert!(panel.is_collapsed("new.rs"));
    });
}

#[gpui::test]
fn unwrapped_diff_lines_remain_horizontally_scrollable(cx: &mut gpui::TestAppContext) {
    use gpui::{point, px, size, Modifiers, ScrollDelta, ScrollEvent, TouchPhase};
    cx.update(|cx| {
        bruhs_ui::init(cx);
        crate::theme::apply_bruhs_theme(cx);
    });
    let (panel, cx) = cx.add_window_view(|_, cx| super::DiffPanelView::new(cx));
    cx.simulate_resize(size(px(640.0), px(480.0)));
    panel.update(cx, |panel, cx| {
        panel.project_path = Some("/synthetic/ui-audit".into());
        panel.wrap = false;
        panel.working_tree = super::LoadedDiff::new(vec![super::DesktopDiffFile {
            path: "audit-long.rs".into(),
            added: true,
            deleted: false,
            is_binary: false,
            hunks: vec![super::Hunk {
                header: "@@ -0,0 +1 @@".into(),
                lines: vec![super::DiffLine {
                    kind: LineKind::Add,
                    old_no: None,
                    new_no: Some(1),
                    text: format!("{} THE_LINE_END", "long_value ".repeat(80)),
                }],
            }],
        }]);
        cx.notify();
    });
    cx.run_until_parked();
    let selector: &'static str = Box::leak(
        format!("desktop-diff-body-{}", super::element_key("audit-long.rs")).into_boxed_str(),
    );
    let before = cx.debug_bounds(selector).expect("unwrapped diff body");
    assert!(
        before.size.width > px(640.0),
        "the complete line must retain its width"
    );
    cx.simulate_event(ScrollEvent {
        position: point(px(320.0), before.center().y),
        delta: ScrollDelta::Pixels(point(px(-1000.0), px(0.0))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    cx.run_until_parked();
    let after = cx.debug_bounds(selector).expect("scrolled diff body");
    assert!(
        after.left() < before.left(),
        "horizontal input must reveal the line ending"
    );
}

fn call(tool: &str, input: serde_json::Value) -> DesktopToolCall {
    DesktopToolCall {
        text_offset: None,
        id: format!("{tool}-{}", input.to_string().len()),
        tool: tool.to_string(),
        input,
        output: Some("ok".to_string()),
        is_error: false,
    }
}

fn assistant_with(calls: Vec<DesktopToolCall>) -> Message {
    Message {
        role: MessageRole::Assistant,
        content: "done".into(),
        model: None,
        thinking: Default::default(),
        usage: None,
        duration_ms: None,
        started_at_ms: None,
        completed_at_ms: None,
        tool_calls: calls,
        files: Vec::new(),
        state: TurnState::Finished,
        checkpoint: None,
        peel: None,
    }
}

#[test]
fn a_removed_line_starting_with_dashes_is_a_removal_not_a_header() {
    // Removing the SQL comment `-- old` prints `--- old` in the hunk.
    let diff =
        "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,1 @@\n--- old\n keep\n";
    let files = parse_unified(diff);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "q.sql");
    assert!(!files[0].added && !files[0].deleted);
    let lines = &files[0].hunks[0].lines;
    assert_eq!(lines[0].kind, LineKind::Remove);
    assert_eq!(lines[0].text, "-- old");
    assert_eq!(lines[1].kind, LineKind::Context);
}

#[test]
fn lcs_rows_numbering() {
    let rows = lcs_diff(
        "fn a() {}\nfn b() {}\nfn c() {}",
        "fn a() {}\nfn B() {}\nfn c() {}",
    );
    let kinds: Vec<LineKind> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        vec![
            LineKind::Context,
            LineKind::Remove,
            LineKind::Add,
            LineKind::Context
        ]
    );
    assert_eq!((rows[1].old_no, rows[1].new_no), (Some(2), None));
    assert_eq!((rows[2].old_no, rows[2].new_no), (None, Some(2)));
    assert_eq!((rows[3].old_no, rows[3].new_no), (Some(3), Some(3)));
    assert!(lcs_diff("", "a\nb").iter().all(|r| r.kind == LineKind::Add));
    assert!(lcs_diff("same", "same")
        .iter()
        .all(|r| r.kind == LineKind::Context));
}

#[test]
fn changed_files_from_tool_calls_handles_edit_multiedit_write() {
    let calls = vec![
        call(
            "Edit",
            json!({ "file_path": "/r/src/a.rs", "old_string": "old();", "new_string": "new();" }),
        ),
        call(
            "MultiEdit",
            json!({ "file_path": "/r/src/a.rs", "edits": [
                { "old_string": "x", "new_string": "y" },
                { "old_string": "p", "new_string": "q" }
            ]}),
        ),
        call(
            "Write",
            json!({ "file_path": "/r/new.txt", "content": "hello\nworld" }),
        ),
        call("Read", json!({ "file_path": "/r/ignored.rs" })),
    ];
    let files = changed_files_from_tool_calls(&calls, Some("/r"));
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!(files[0].hunks.len(), 3);
    assert_eq!(files[0].hunks[2].header, "@@ edit 3 @@");
    assert!(!files[0].added);
    assert_eq!(files[1].path, "new.txt");
    assert!(files[1].added);
    assert_eq!(files[1].additions(), 2);
    let mut failed = call(
        "Edit",
        json!({ "file_path": "/r/x.rs", "old_string": "a", "new_string": "b" }),
    );
    failed.is_error = true;
    assert!(changed_files_from_tool_calls(&[failed], Some("/r")).is_empty());
    assert_eq!(relative_path("/r/a.rs", Some("/r/")), "a.rs");
    assert_eq!(
        relative_path("/elsewhere/a.rs", Some("/r")),
        "/elsewhere/a.rs"
    );
}

#[test]
fn turn_files_from_messages_labels_turns_by_prompt() {
    let mut user = Message::user("Fix the parser\nplease");
    user.content = "Fix the parser\nplease".into();
    let messages = vec![
        user,
        assistant_with(vec![call(
            "Write",
            json!({ "file_path": "/r/p.rs", "content": "x" }),
        )]),
        Message::user("just chat"),
        assistant_with(vec![]),
    ];
    let turns = turn_files_from_messages(&messages, Some("/r"));
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].label, "Turn: Fix the parser");
    assert_eq!(turns[0].prompt, "Fix the parser\nplease");
    assert_eq!(
        review_scope_key("/repo", &format!("turn:{}", turns[0].prompt)),
        format!("/repo\u{1f}turn:{}", turns[0].prompt)
    );
    assert_eq!(turns[0].files[0].path, "p.rs");
    assert!(file_matches_filter("src/a.rs", DiffReviewFilter::Code));
    assert!(!file_matches_filter("README.md", DiffReviewFilter::Code));
    assert!(file_matches_filter(
        "src/a.test.ts",
        DiffReviewFilter::Tests
    ));
    assert!(file_matches_filter("README.md", DiffReviewFilter::Docs));
    assert!(file_matches_filter("pnpm-lock.yaml", DiffReviewFilter::All));
    assert!(!file_matches_filter(
        "pnpm-lock.yaml",
        DiffReviewFilter::Code
    ));
    assert_eq!(DiffReviewFilter::Docs.empty_label(), "No doc changes.");
    assert_eq!(DiffScope::parse("turn-2"), DiffScope::Turn(2));
    assert_eq!(DiffScope::parse("working-tree"), DiffScope::WorkingTree);
    assert_eq!(DiffScope::Turn(1).value(), "turn-1");
}

const RAW: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n fn main() {\n-    old();\n+    new();\n+    more();\n }\n@@ -12,2 +13,2 @@ fn x()\n a\n b\ndiff --git a/img.png b/img.png\nBinary files a/img.png and b/img.png differ\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+hello\n+world\n";

#[test]
fn parses_multi_file_unified_diff() {
    let files = parse_unified(RAW);
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!(files[0].hunks.len(), 2);
    assert_eq!(files[0].hunks[0].header, "@@ -1,3 +1,4 @@");
    assert_eq!((files[0].additions(), files[0].deletions()), (2, 1));
    let rows = &files[0].hunks[0].lines;
    assert_eq!(rows[0].kind, LineKind::Context);
    assert_eq!((rows[0].old_no, rows[0].new_no), (Some(1), Some(1)));
    assert_eq!(rows[1].kind, LineKind::Remove);
    assert_eq!(rows[1].old_no, Some(2));
    assert_eq!(rows[2].kind, LineKind::Add);
    assert_eq!(rows[2].new_no, Some(2));
    assert!(files[1].is_binary);
    assert!(!files[1].added && !files[1].deleted);
}

#[test]
fn unified_files_carry_add_delete_flags() {
    let files = parse_unified(RAW);
    assert!(files[2].added);
    assert!(!files[2].deleted);
    assert_eq!(files[2].path, "new.txt");
    let deleted = parse_unified(
            "diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-bye\n",
        );
    assert!(deleted[0].deleted);
    assert_eq!(deleted[0].path, "gone.rs");
    assert_eq!(diff_totals(&files), (4, 1));
}

#[test]
fn unmodified_gaps_come_from_hunk_headers() {
    assert_eq!(hunk_old_range("@@ -12,7 +12,9 @@ fn x()"), Some((12, 7)));
    assert_eq!(hunk_old_range("@@ -5 +5 @@"), Some((5, 1)));
    assert_eq!(hunk_old_range("edit"), None);
    assert_eq!(unmodified_gap(None, "@@ -1,3 +1,4 @@"), None);
    assert_eq!(
        unmodified_gap(Some("@@ -1,3 +1,4 @@"), "@@ -12,2 +13,2 @@"),
        Some(8)
    );
    assert_eq!(
        unmodified_gap(Some("@@ -1,3 +1,4 @@"), "@@ -4,2 +5,2 @@"),
        None
    );
}

#[test]
fn first_new_line_and_split_path() {
    let files = parse_unified(RAW);
    assert_eq!(first_new_line(&files[0]), Some(1));
    assert_eq!(first_new_line(&files[1]), None);
    assert_eq!(
        split_path("src/views/a.rs"),
        ("src/views/".to_string(), "a.rs".to_string())
    );
    assert_eq!(
        split_path("README.md"),
        (String::new(), "README.md".to_string())
    );
}

#[test]
fn find_checks_the_path_then_each_hunk_line() {
    use bruhs_models::logic::diff::{DiffLine, Hunk, LineKind};
    let file = super::DesktopDiffFile {
        path: "src/renamed.rs".into(),
        added: false,
        deleted: false,
        is_binary: false,
        hunks: vec![Hunk {
            header: "@@ -1,2 +1,2 @@".into(),
            lines: vec![
                DiffLine {
                    kind: LineKind::Context,
                    old_no: Some(1),
                    new_no: Some(1),
                    text: "fn untouched() {}".into(),
                },
                DiffLine {
                    kind: LineKind::Add,
                    old_no: None,
                    new_no: Some(2),
                    text: "fn renamed() {}".into(),
                },
            ],
        }],
    };
    let hits = find_in_diff_files("renam", &[file]);
    assert_eq!(hits[0].line, None);
    assert_eq!(hits[1].line, Some(1));
    assert_eq!(hits[1].start, 3);
}
