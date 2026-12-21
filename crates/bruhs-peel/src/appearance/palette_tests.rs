use super::tests::{assert_palette, snapshot};
use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
use peel::{Input, Rgb};
use serde_json::json;

#[test]
fn settings_palette_advanced_colors_filter_and_display_without_leaking_to_other_windows() {
    let mut ui = snapshot(json!({"appearance":{"scheme":"dark"}}));
    let other = snapshot(json!({"appearance":{"scheme":"light","light_theme":"grove"}}));
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Slate".into())));
    assert!(ui.input("theme-editor-advanced", Input::Activate));
    assert!(ui.input("theme-role-filter", Input::Edit("unknown".into())));
    assert!(ui.node("theme-no-colors").is_some());
    for (key, value) in [
        ("sidebar", "#262242"),
        ("chat-bubble", "#292641"),
        ("code", "#22213c"),
        ("surface-floating", "#272333"),
    ] {
        assert!(ui.input("theme-role-filter", Input::Edit(key.into())));
        assert!(ui.input("theme-role-filter", Input::Activate));
        assert_eq!(ui.take_focus(), Some("theme-role-value"));
        assert!(ui.input("theme-role-value", Input::Edit(value.into())));
    }
    assert!(ui.input("theme-editor-advanced", Input::Activate));
    assert!(ui.input("theme-role-accent-fill", Input::Edit("#f0a450".into())));
    assert_palette(&other, ThemeFamily::Grove, ThemeMode::Light);
    assert!(ui.input("theme-editor-save", Input::Activate));
    assert!(ui.dismiss_dialog());
    let _guard = ui.model().appearance.enter();
    assert_eq!(super::sidebar(), Rgb::from_hex(0x262242));
    assert_eq!(super::bubble(Rgb(0, 0, 0)), Rgb::from_hex(0x292641));
    assert_eq!(
        super::transcript().layout.unwrap().code.fill,
        Rgb::from_hex(0x22213c)
    );
    assert_eq!(super::floating(), Rgb::from_hex(0x272333));
}

#[test]
fn settings_palette_duplicate_identity_cannot_replace_an_installed_theme() {
    let mut ui = snapshot(
        json!({"appearance":{"scheme":"dark"},"custom_themes":{"themes":[{"bruhs-theme":1,"id":"forest","name":"Grove at dusk","modes":{"dark":{"canvas":"#163925"}}}]}}),
    );
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-editor-name", Input::Edit("Forest".into())));
    assert!(ui.input("theme-editor-save", Input::Activate));
    assert!(ui.node("theme-editor-error").is_some());
    assert!(ui.model().layout.themes.edits.is_empty());
    assert_eq!(
        ui.model().layout.themes.installed()[0].name,
        "Grove at dusk"
    );
}
