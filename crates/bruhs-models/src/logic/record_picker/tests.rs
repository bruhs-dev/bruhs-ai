use super::*;

#[test]
fn keys_move_the_highlight_in_both_spellings() {
    assert_eq!(navigate(23, 10_000, "ArrowDown"), Some(24));
    assert_eq!(navigate(23, 10_000, "down"), Some(24));
    assert_eq!(navigate(24, 10_000, "up"), Some(23));
    assert_eq!(navigate(0, 10_000, "end"), Some(9_999));
    assert_eq!(navigate(9_999, 10_000, "home"), Some(0));
    assert_eq!(navigate(24, 10_000, "pagedown"), Some(48));
    assert_eq!(navigate(2, 10_000, "pageup"), Some(0));
    assert_eq!(navigate(0, 10_000, "tab"), None);
}

#[test]
fn search_reads_label_or_group_and_pages_hold_24() {
    let index = RecordIndex::new([("Café plan", Some("Document")), ("Ship it", Some("Task"))]);
    assert_eq!(index.matching("  CAFÉ "), vec![0]);
    assert_eq!(index.matching("task"), vec![1]);
    assert_eq!(index.matching(""), vec![0, 1]);
    assert!(index.matching("plan task").is_empty());
    assert_eq!(page_start(100, 30), 24);
    assert_eq!(page_start(0, 5), 0);
    assert_eq!(page_label(100, 30), "2 / 5");
    assert_eq!(page_label(0, 0), "1 / 1");
    assert_eq!(match_count_label(1), "1 matching record");
    assert_eq!(match_count_label(3), "3 matching records");
}
