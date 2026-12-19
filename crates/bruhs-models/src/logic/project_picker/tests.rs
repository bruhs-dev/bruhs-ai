use super::*;

#[test]
fn project_picker_splits_partial_paths_on_the_host_separator() {
    assert_eq!(split_path("~/code/bru", false), ("~/code/", "bru"));
    assert_eq!(split_path("~/code/", false), ("~/code/", ""));
    assert_eq!(split_path("~", false), ("~", ""));
    assert_eq!(split_path("C:\\code\\Bru", true), ("C:\\code\\", "Bru"));
    assert_eq!(split_path("my\\folder", false), ("", "my\\folder"));
}

#[test]
fn project_picker_completes_the_shared_prefix_or_enters_a_match() {
    let names = ["bruhs-ai", "bruhs-site", "Desktop", "Équipe", "Étude"];
    assert!(matches!(
        complete("b", names.into_iter()),
        Some(Completion::Prefix("bruhs-"))
    ));
    assert!(matches!(
        complete("DESK", names.into_iter()),
        Some(Completion::Folder("Desktop"))
    ));
    assert!(complete("É", names.into_iter()).is_none());
}
