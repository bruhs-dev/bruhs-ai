use super::*;

#[test]
fn thread_details_scripts_read_desktop_actions_and_preserve_preferences_on_unrelated_saves() {
    for valid in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = fixture(dir.path());
        let mut root = read(&path);
        root["project_actions"] = if valid {
            json!({"":[{"id":"test","name":"Check","command":"pwd","future_field":42}]})
        } else {
            json!({"future":"keep"})
        };
        root["thread_preferred_scripts"] = json!({"/project":"test"});
        fs::write(&path, serde_json::to_vec(&root).unwrap()).unwrap();
        let mut ui = window(dir.path(), &path).unwrap();
        let state = &ui.model().panel.scripts;
        assert_eq!(state.invalid, !valid);
        if valid {
            assert_eq!(state.book.as_ref().unwrap()[""][0].command, "pwd");
        }
        assert_eq!(state.preferred.as_ref().unwrap()["/project"], "test");
        assert!(ui.input("draft", Input::Edit("draft edit".into())));
        save(&mut ui);
        let written = read(&path);
        for key in ["project_actions", "thread_preferred_scripts"] {
            assert_eq!(written[key], root[key]);
        }
    }
}

#[test]
fn thread_details_scripts_clear_removed_shortcuts_urls_and_preferences_on_disk() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut root = read(&path);
    root["project_actions"] = json!({"/project":[{"id":"test","name":"Check","command":"pwd","shortcut":"mod+alt+r","preview_url":"http://localhost:3000","future_field":42}]});
    root["thread_preferred_scripts"] = json!({"/project":"test","/other":"build"});
    fs::write(&path, serde_json::to_vec(&root).unwrap()).unwrap();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |app| {
        let s = &mut app.panel.scripts;
        let script = &mut Arc::make_mut(s.book.as_mut().unwrap())
            .get_mut("/project")
            .unwrap()[0];
        script.name = "Renamed".into();
        script.shortcut = None;
        script.preview_url = None;
        Arc::make_mut(s.preferred.as_mut().unwrap()).remove("/project");
    })
    .unwrap();
    assert!(ui.input("draft", Input::Edit("save changes".into())));
    save(&mut ui);
    let written = read(&path);
    let item = &written["project_actions"]["/project"][0];
    assert_eq!(item["future_field"], 42);
    assert_eq!(item["name"], "Renamed");
    assert!(
        item["shortcut"].is_null(),
        "cleared script shortcut was restored from disk"
    );
    assert!(item["preview_url"].is_null());
    assert_eq!(
        written["thread_preferred_scripts"],
        json!({"/other":"build"})
    );
    drop(ui);
    let reopened = window(dir.path(), &path).unwrap();
    assert!(
        reopened.model().panel.scripts.book.as_ref().unwrap()["/project"][0]
            .shortcut
            .is_none()
    );
}
