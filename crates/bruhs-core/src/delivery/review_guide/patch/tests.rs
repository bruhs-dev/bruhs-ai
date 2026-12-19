use super::*;
use std::io::Write;

#[test]
fn pages_seek_across_a_large_replacement_and_read_both_sides_after_a_type_change() {
    let mut file = bruhs_os::temp::tempfile().unwrap();
    writeln!(file,"diff --git a/search b/search\ndeleted file mode 100644\n--- a/search\n+++ /dev/null\n@@ -1,6000 +0,0 @@").unwrap();
    for i in 1..=6000 {
        writeln!(file, "-old {i} {}", "a".repeat(100)).unwrap();
    }
    writeln!(file,"\\ No newline at end of file\ndiff --git a/search b/search\nnew file mode 120000\n--- /dev/null\n+++ b/search\n@@ -0,0 +1,6000 @@").unwrap();
    for i in 1..=6000 {
        writeln!(file, "+new {i} {}", "z".repeat(100)).unwrap();
    }
    file.rewind().unwrap();
    let patch = Patch::open(file).unwrap();
    assert_eq!(patch.files.len(), 1);
    assert_eq!(patch.files["search"].hunks.len(), 2);
    assert!(!patch.files["search"].metadata.is_deleted());
    let page = patch.page("search", 1, 5943).unwrap().unwrap();
    assert_eq!(page["lines"][0][0], Value::Null);
    assert_eq!(page["lines"][0][1], 5944);
    assert_eq!(
        patch.snippet("search", GuideSide::New, 5944, 5945).unwrap(),
        format!("new 5944 {}\nnew 5945 {}", "z".repeat(100), "z".repeat(100))
    );
    assert_eq!(
        patch.snippet("search", GuideSide::Old, 6000, 6000).unwrap(),
        format!("old 6000 {}", "a".repeat(100))
    );
}

#[test]
fn incomplete_hunks_never_become_citable_and_minified_lines_can_be_paged_past() {
    let mut incomplete = bruhs_os::temp::tempfile().unwrap();
    writeln!(incomplete, "diff --git a/a b/a\n@@ -0,0 +1,2 @@\n+first").unwrap();
    incomplete.rewind().unwrap();
    assert!(Patch::open(incomplete).is_err());
    let mut file = bruhs_os::temp::tempfile().unwrap();
    writeln!(
        file,
        "diff --git a/a b/a\n@@ -0,0 +1,2 @@\n+{}\n+last",
        "x".repeat(2 * 1024 * 1024)
    )
    .unwrap();
    file.rewind().unwrap();
    let patch = Patch::open(file).unwrap();
    let page = patch.page("a", 0, 0).unwrap().unwrap();
    assert_eq!(page["lines"][0][2].as_str().unwrap().len(), 512);
    assert!(patch.snippet("a", GuideSide::New, 1, 1).is_err());
    assert_eq!(patch.snippet("a", GuideSide::New, 2, 2).unwrap(), "last");
}
