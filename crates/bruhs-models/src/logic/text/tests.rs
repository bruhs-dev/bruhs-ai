#[test]
fn project_badges_follow_the_folder_across_aliases_and_platforms() {
    use super::project_initials;

    assert_eq!(project_initials("/code/bruhs-ai/", "Renamed"), "BA");
    assert_eq!(project_initials(r"C:\work\studio", "Renamed"), "ST");
    assert_eq!(project_initials("/code/.hidden", ""), "HI");
    assert_eq!(project_initials("/code/e\u{301}tude", ""), "E\u{301}T");
    assert_eq!(project_initials("/code/x", ""), "X");
    assert_eq!(project_initials("", "Old Project"), "OP");
    assert_eq!(project_initials("/", ""), "PR");
}

#[test]
fn rename_rejects_empty_and_unchanged() {
    use super::resolve_rename;
    assert_eq!(resolve_rename("   ", "Old"), None);
    assert_eq!(resolve_rename("Old", "Old"), None);
    assert_eq!(
        resolve_rename("  New name ", "Old"),
        Some("New name".to_string())
    );
}

#[test]
fn plain_title_drops_paired_backticks_only() {
    use super::plain_title;
    assert_eq!(
        plain_title("Implement `compute_invoice` in `invoice.py`"),
        "Implement compute_invoice in invoice.py"
    );
    assert_eq!(plain_title("Plain title"), "Plain title");
    assert_eq!(plain_title("Why does ` break it"), "Why does ` break it");
    assert_eq!(
        plain_title("Implement `compute_invoice` in `invoice.py` exactly as `SPEC…"),
        "Implement compute_invoice in invoice.py exactly as SPEC…"
    );
}

use super::*;

#[test]
fn truncate_utf8_respects_char_boundaries() {
    let mut s = "héllo".to_string();
    truncate_utf8(&mut s, 2);
    assert_eq!(s, "h");
    let mut ok = "abc".to_string();
    truncate_utf8(&mut ok, 10);
    assert_eq!(ok, "abc");
    let mut crab = "🦀🦀".to_string();
    truncate_utf8(&mut crab, 5);
    assert_eq!(crab, "🦀");
    truncate_utf8(&mut crab, 0);
    assert_eq!(crab, "");
}

#[test]
fn url_components_keep_only_unreserved_characters() {
    assert_eq!(super::url_component("a b/c"), "a%20b%2Fc");
    assert_eq!(super::url_component("~/my-agent_1.x"), "~%2Fmy-agent_1.x");
    assert_eq!(super::url_component("é&="), "%C3%A9%26%3D");
}
