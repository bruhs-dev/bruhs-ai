use super::*;

#[test]
fn overlap_is_the_same_directory_or_a_parent() {
    assert!(paths_overlap("/repo", "/repo"));
    assert!(paths_overlap("/repo/", "/repo"));
    assert!(paths_overlap("/repo", "/repo/child"));
    assert!(paths_overlap(r"C:\repo", r"C:\repo\child"));
    assert!(!paths_overlap("/repo", "/repo-other"));
    assert!(!paths_overlap("/repo/child", "/repo/child-2"));
    assert!(!paths_overlap("", "/repo"));
    assert!(!paths_overlap("  ", "/repo"));
}

#[test]
fn file_revert_waits_for_a_checkpoint_and_a_free_worktree() {
    assert!(!offer_file_revert(None));
    assert!(!offer_file_revert(Some("  ")));
    assert!(offer_file_revert(Some("/wt")));
    assert_eq!(
        file_revert_block("/wt", None, std::iter::empty()),
        Some(NO_CHECKPOINT)
    );
    assert_eq!(
        file_revert_block("/wt", Some("  "), std::iter::empty()),
        Some(NO_CHECKPOINT)
    );
    assert_eq!(
        file_revert_block("/wt", Some("abc"), ["/wt/nested"]),
        Some(DIRECTORY_IN_USE)
    );
    assert_eq!(file_revert_block("/wt", Some("abc"), ["/other"]), None);
}
