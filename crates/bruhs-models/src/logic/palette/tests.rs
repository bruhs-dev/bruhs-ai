use super::*;
use std::collections::HashSet;

#[test]
fn catalog_ids_are_unique_and_grouping_is_contiguous() {
    let mut ids = HashSet::new();
    for action in PALETTE_ACTIONS {
        assert!(ids.insert(action.id), "duplicate id {}", action.id);
    }

    let grouped = grouped_actions("");
    assert_eq!(grouped.len(), PALETTE_ACTIONS.len());
    let mut seen = HashSet::new();
    let mut prev = None;
    for action in grouped {
        if prev != Some(action.group) {
            assert!(seen.insert(action.group), "group must be contiguous");
            prev = Some(action.group);
        }
    }
}

#[test]
fn selection_navigation_clamps_and_wraps() {
    assert_eq!(clamp_selected_index(0, 0), 0);
    assert_eq!(clamp_selected_index(12, 7), 6);
    assert_eq!(move_selected_index(0, 7, "ArrowDown"), Some(1));
    assert_eq!(move_selected_index(6, 7, "down"), Some(0));
    assert_eq!(move_selected_index(0, 7, "ArrowUp"), Some(6));
    assert_eq!(move_selected_index(9, 7, "up"), Some(5));
    assert_eq!(move_selected_index(0, 0, "ArrowDown"), Some(0));
    assert_eq!(move_selected_index(0, 7, "Enter"), None);
}

#[test]
fn thread_link_and_word_matching() {
    assert_eq!(thread_link_id("  bruhs://thread/abc123/ "), Some("abc123"));
    assert_eq!(thread_link_id("bruhs://thread/"), None);
    assert_eq!(thread_link_id("https://example.com"), None);
    assert!(text_matches_query("Hello World Project", "proj hello"));
    assert!(!text_matches_query("Hello World", "proj"));
    assert!(text_matches_query("Anything", "   "));
}
