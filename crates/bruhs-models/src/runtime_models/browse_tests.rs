use super::*;

#[test]
fn routes_group_acp_instances_and_runtimes() {
    assert_eq!(model_route("acp/team/default"), "acp/team");
    assert_eq!(model_route("cursor/gpt-5"), "cursor");
    assert_eq!(model_route("gpt-5.5"), "codex");
}

#[test]
fn the_browser_opens_favorites_then_the_current_runtime_and_cycles_with_wrap() {
    let saved = BTreeSet::from([favorite_key("acp/team/default")]);
    let ids = ["acp/team/default", "acp/other/default", "gpt-5.4"];
    let browser = ModelBrowser::new(ids.into_iter(), None, "gpt-5.4", &saved);
    assert_eq!(
        browser.tabs,
        ["favorites", "acp/team", "acp/other", "codex"].map(String::from)
    );
    assert_eq!(browser.active, FAVORITES_TAB);
    assert!(browser.includes(ids[0], &saved));
    assert!(!browser.includes(ids[1], &saved));
    assert_eq!(browser.adjacent_tab(false), "codex");
    assert_eq!(browser.adjacent_tab(true), "acp/team");
    let rest = ModelBrowser::new(ids[1..].iter().copied(), None, "gpt-5.4", &saved);
    assert_eq!(rest.active, "codex");
    let kept = ModelBrowser::new(
        ids[1..].iter().copied(),
        Some("acp/other"),
        "gpt-5.4",
        &saved,
    );
    assert_eq!(kept.active, "acp/other");
    let gone = ModelBrowser::new(ids[1..].iter().copied(), Some("cursor"), "cursor/x", &saved);
    assert_eq!(gone.active, "acp/other");
    assert_eq!(adjacent_tab(&rest.tabs, "missing", true), None);
}
