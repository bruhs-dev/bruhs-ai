use super::*;

#[test]
fn settings_word_wrap_patches_only_the_font_choice_across_restarts() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["fonts"] =
        json!({"wrap":false,"hide_context_after_start":true,"unknown":{"name":"Café"}});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();

    for (key, expected, active) in [
        ("wrap-on", json!(true), "wrap-off"),
        ("wrap-default", Value::Null, "wrap-on"),
        ("wrap-off", json!(false), "wrap-default"),
    ] {
        let mut ui = window(dir.path(), &path).unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.node(active).unwrap().control.name().contains('✓'));
        assert!(ui.input(key, Input::Activate));
        save(&mut ui);
        drop(ui);
        state["fonts"]["wrap"] = expected;
        assert_eq!(read(&path)["fonts"], state["fonts"]);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_browser_profile_and_display_edits_preserve_unrelated_preferences() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["browser_preferences"] = json!({"engine":"brave", "zoom_percent":110, "foreign":{"version":77}, "viewport":{"mode":"fill","prior":"old"}});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-browser", Input::Activate));
    assert!(ui.input("browser-profile-name", Input::Edit("Research".into())));
    assert!(ui.input("browser-add-profile", Input::Activate));
    save(&mut ui);
    assert!(ui.input("browser-profile", Input::Activate));
    assert!(ui.input("browser-choices", Input::Open(1)));
    save(&mut ui);
    assert!(ui.input("browser-viewport", Input::Activate));
    assert!(ui.input("browser-choices", Input::Open(4)));
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    let saved = &after["browser_preferences"];
    assert_eq!(saved["engine"], "brave");
    assert_eq!(saved["foreign"]["version"], 77);
    assert_eq!(saved["zoom_percent"], 110);
    assert_eq!(saved["viewport"]["mode"], "iphone-12-pro");
    assert_eq!(saved["viewport"]["prior"], "old");
    assert_eq!(saved["profiles"][0]["name"], "Research");
    assert_eq!(saved["default_profile"], saved["profiles"][0]["id"]);
    let ui = window(dir.path(), &path).unwrap();
    let prefs = ui.model().panel.browser_settings().unwrap();
    assert_eq!(prefs.viewport.dimensions(), Some((390, 844)));
    assert_eq!(prefs.default_profile, Some(prefs.profiles[0].id));
}
