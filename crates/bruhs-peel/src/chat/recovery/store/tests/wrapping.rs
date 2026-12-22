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
