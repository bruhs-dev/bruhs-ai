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
    let files =
        parse_unified("diff --git a/file b/file\n@@ -1,4 +1,4 @@\n-a\n-b\n+c\n same\n-d\n+e\n+f\n");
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
