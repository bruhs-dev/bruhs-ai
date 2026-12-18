use super::*;

#[test]
fn terminal_title_prefers_project_then_folder_then_home() {
    assert_eq!(terminal_title(Some("/a/b/proj"), Some("Proj")), "Proj");
    assert_eq!(terminal_title(Some("/a/b/proj/"), None), "proj");
    assert_eq!(terminal_title(None, Some("  ")), "Home");
    assert_eq!(terminal_title(None, None), "Home");
    assert_eq!(terminal_title(Some("/"), None), "Home");
    assert_eq!(terminal_title(Some("relative"), None), "relative");
}
