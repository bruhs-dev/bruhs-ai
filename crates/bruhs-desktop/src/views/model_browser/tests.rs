use super::{favorite_key, Browser, Favorites, FAVORITES};
#[test]
fn model_picker_favorites_follow_the_provider_instance_and_its_availability() {
    let saved = Favorites::from([
        favorite_key("acp/team/default"),
        favorite_key("codex/gpt-5.5"),
    ]);
    assert_eq!(favorite_key("gpt-5.5"), favorite_key("codex/gpt-5.5"));
    assert_ne!(favorite_key("cursor/gpt-5.5"), favorite_key("gpt-5.5"));
    let models = ["acp/team/default", "acp/other/default", "gpt-5.4"];
    let browser = Browser::new(models.into_iter(), None, "gpt-5.4", &saved);
    assert_eq!(browser.active, FAVORITES);
    assert!(browser.includes(models[0], &saved));
    assert!(!browser.includes(models[1], &saved));
    let remaining = Browser::new(models[1..].iter().copied(), None, "gpt-5.4", &saved);
    assert_eq!(remaining.active, "codex");
}
