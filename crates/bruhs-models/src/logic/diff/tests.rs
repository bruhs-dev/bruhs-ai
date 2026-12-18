use super::*;

fn kinds(lines: &[DiffLine]) -> String {
    lines
        .iter()
        .map(|l| match l.kind {
            LineKind::Context => ' ',
            LineKind::Add => '+',
            LineKind::Remove => '-',
        })
        .collect()
}

#[test]
fn identical_inputs_are_all_context() {
    let d = lcs_diff("a\nb\nc", "a\nb\nc");
    assert_eq!(kinds(&d), "   ");
    assert_eq!(d[2].old_no, Some(3));
    assert_eq!(d[2].new_no, Some(3));
}

#[test]
fn long_equal_prefix_preserves_line_numbers_and_removal_ties() {
    let prefix = "same\n".repeat(1500);
    let lines = lcs_diff(&format!("{prefix}a\nb"), &format!("{prefix}b\na"));
    assert!(lines[..1500]
        .iter()
        .all(|line| line.kind == LineKind::Context));
    assert_eq!(
        &lines[1500..],
        &[
            removed(1501, "a"),
            context(1502, 1501, "b"),
            added(1502, "a"),
        ]
    );
}

#[test]
fn insertion_in_middle() {
    let d = lcs_diff("a\nc", "a\nb\nc");
    assert_eq!(kinds(&d), " + ");
    assert_eq!(d[1].text, "b");
    assert_eq!(d[1].old_no, None);
    assert_eq!(d[1].new_no, Some(2));
}

#[test]
fn replacement_keeps_shared_lines() {
    let d = lcs_diff(
        "fn a() {}\nfn b() {}\nfn c() {}",
        "fn a() {}\nfn B() {}\nfn c() {}",
    );
    assert_eq!(kinds(&d), " -+ ");
    assert_eq!(
        stats(&d),
        DiffStats {
            additions: 1,
            deletions: 1
        }
    );
    // Desktop `lcs_rows_numbering`.
    assert_eq!((d[1].old_no, d[1].new_no), (Some(2), None));
    assert_eq!((d[2].old_no, d[2].new_no), (None, Some(2)));
    assert_eq!((d[3].old_no, d[3].new_no), (Some(3), Some(3)));
}

#[test]
fn empty_old_is_all_additions() {
    let d = lcs_diff("", "x\ny");
    assert_eq!(kinds(&d), "++");
    assert_eq!(stats(&d).additions, 2);
}

#[test]
fn unbalanced_edits_skip_impossible_searches_and_keep_exact_matches() {
    let small = "keep\n".repeat(8);
    let expanded = format!("start\n{small}{}", "end\n".repeat(MAX_MYERS_D));
    // The middle exceeds the small-table cutoff, but still fits the exact fallback.
    let inserted = lcs_diff(&small, &expanded);
    assert_eq!(inserted[1], context(1, 2, "keep"));
    assert_eq!(stats(&inserted).additions, MAX_MYERS_D + 1);
    let deleted = lcs_diff(&expanded, &small);
    assert_eq!(deleted[1], context(2, 1, "keep"));
    assert_eq!(stats(&deleted).deletions, MAX_MYERS_D + 1);

    // Exactly at the limit, Myers still succeeds where pairwise would lose a match.
    let large = "keep\n".repeat(1_500);
    let expanded = format!("start\n{large}{}", "end\n".repeat(MAX_MYERS_D - 1));
    let inserted = lcs_diff(&large, &expanded);
    assert_eq!(inserted[1], context(1, 2, "keep"));
    assert_eq!(stats(&inserted).deletions, 0);
}

#[test]
fn oversized_inputs_fall_back_to_pairwise() {
    let old = "a\n".repeat(2_001);
    let new = format!("b\n{}", "a\n".repeat(2_000));
    let d = lcs_diff(&old, &new);
    // Line 1 differs, the rest line up.
    assert_eq!(&kinds(&d)[..3], "-+ ");
}

#[test]
fn oversized_high_distance_inputs_use_pairwise_fallback() {
    let old = (0..2_050)
        .map(|i| format!("old-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let new = (0..2_050)
        .map(|i| format!("new-{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let d = lcs_diff(&old, &new);
    assert_eq!(
        stats(&d),
        DiffStats {
            additions: 2_050,
            deletions: 2_050
        }
    );
}

const RAW: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n fn main() {\n-    old();\n+    new();\n+    more();\n }\n@@ -12,2 +13,2 @@ fn x()\n a\n b\ndiff --git a/img.png b/img.png\nBinary files a/img.png and b/img.png differ\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+hello\n+world\n";

#[test]
fn parses_multi_file_unified_diff() {
    let files = parse_unified(RAW);
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].display_path(), "src/a.rs");
    assert_eq!(files[0].hunks.len(), 2);
    assert_eq!(files[0].hunks[0].header, "@@ -1,3 +1,4 @@");
    assert_eq!(files[0].hunks[1].header, "@@ -12,2 +13,2 @@");
    assert_eq!(kinds(&files[0].hunks[0].lines), " -++ ");
    let rows = &files[0].hunks[0].lines;
    assert_eq!((rows[0].old_no, rows[0].new_no), (Some(1), Some(1)));
    assert_eq!(rows[1].old_no, Some(2));
    assert_eq!(rows[2].new_no, Some(2));
    assert_eq!(rows[3].new_no, Some(3));
    assert_eq!(files[0].hunks[1].lines[0].old_no, Some(12));
    assert_eq!(files[0].hunks[1].lines[0].new_no, Some(13));
    assert_eq!(
        files[0].stats(),
        DiffStats {
            additions: 2,
            deletions: 1
        }
    );
    assert!(files[1].is_binary);
    assert!(!files[1].is_added() && !files[1].is_deleted());
    assert_eq!(files[2].old_path, None);
    assert!(files[2].is_added() && !files[2].is_deleted());
    assert_eq!(files[2].display_path(), "new.txt");
    assert_eq!(files[2].stats().additions, 2);
}

#[test]
fn deleted_files_have_no_new_path() {
    let files = parse_unified(
            "diff --git a/gone.rs b/gone.rs\ndeleted file mode 100644\n--- a/gone.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-bye\n",
        );
    assert!(files[0].is_deleted());
    assert_eq!(files[0].display_path(), "gone.rs");
    assert_eq!(files[0].stats().deletions, 1);
}

#[test]
fn quoted_path_bytes_and_deleted_binaries_keep_review_links_on_the_right_revision() {
    let files = parse_unified(concat!(
            "diff --git \"a/caf\\303\\251.png\" \"b/caf\\303\\251.png\"\n",
            "deleted file mode 100644\nBinary files differ\n",
            "diff --git a/old name b/new name\nsimilarity index 100%\nrename from old name\nrename to new name\n"
        ));
    assert!(files[0].is_binary && files[0].is_deleted());
    assert_eq!(files[0].display_path(), "café.png");
    assert_eq!(files[1].old_path.as_deref(), Some("old name"));
    assert_eq!(files[1].new_path.as_deref(), Some("new name"));
}

#[test]
fn body_lines_that_look_like_file_headers_stay_in_the_hunk() {
    // Removing "-- note" and adding "++ x" render as "--- note" / "+++ x".
    let files = parse_unified(
            "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n select 1;\n--- note\n+++ x\n",
        );
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].old_path.as_deref(), Some("q.sql"));
    assert_eq!(files[0].new_path.as_deref(), Some("q.sql"));
    let lines = &files[0].hunks[0].lines;
    assert_eq!(kinds(lines), " -+");
    assert_eq!(lines[1].text, "-- note");
    assert_eq!(lines[2].text, "++ x");
}

#[test]
fn hunk_header_ranges() {
    assert_eq!(
        parse_hunk_header("@@ -12,7 +12,9 @@ fn x()"),
        HunkRange {
            old_start: 12,
            old_len: 7,
            new_start: 12,
            new_len: 9
        }
    );
    let short = parse_hunk_header("@@ -5 +5 @@");
    assert_eq!((short.old_len, short.new_len), (1, 1));
    let added = parse_hunk_header("@@ -0,0 +1,2 @@");
    assert_eq!((added.old_start, added.old_len), (0, 0));
}

#[test]
fn hunk_header_function_context_is_not_parsed_as_ranges() {
    // Git appends the enclosing function after the second `@@`; its
    // `-`/`+` tokens are not ranges.
    let want = HunkRange {
        old_start: 12,
        old_len: 7,
        new_start: 12,
        new_len: 9,
    };
    assert_eq!(parse_hunk_header("@@ -12,7 +12,9 @@ fn f() -> u8"), want);
    assert_eq!(parse_hunk_header("@@ -12,7 +12,9 @@ a - b + c"), want);
    assert_eq!(parse_hunk_header("@@ -12,7 +12,9 @@ x -1,2 +3,4"), want);
    let files = parse_unified(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@ fn f() -> u8 {\n a\n-b\n+c\n",
        );
    assert_eq!(kinds(&files[0].hunks[0].lines), " -+");
    assert_eq!(files[0].hunks[0].lines[1].old_no, Some(2));
}

#[test]
fn no_newline_marker_is_ignored() {
    let files = parse_unified(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+y\n\\ No newline at end of file\n",
        );
    assert_eq!(kinds(&files[0].hunks[0].lines), "-+");
}
