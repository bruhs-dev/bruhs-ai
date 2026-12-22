use super::*;

#[test]
fn project_command_removal_requires_confirmation_and_keeps_remaining_row_identity() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop-state.json");
    let mut data = workspace();
    data["project_actions"] = json!({"/alpha":[
        {"name":"Build","id":"one","command":"echo one"},
        {"name":"Preview","id":"two","command":"echo two","preview_url":"https://example.invalid"}
    ],"":[{"name":"Shared","id":"one","command":"echo shared"}]});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(root.path(), &path).unwrap();
    let mut reader = window(root.path(), &path).unwrap();
    select_project(&mut reader, "/alpha");
    for key in [
        "settings-project-run",
        "settings-project-edit",
        "settings-project-remove",
        "settings-project-preview-1",
        "settings-environment-run",
        "settings-project-action-add-button",
    ] {
        assert!(!reader.node(key).unwrap().control.is_enabled());
        assert!(!reader.input(key, Input::Activate));
    }
    assert!(reader.take_requests().is_empty());
    drop(reader);
    select_project(&mut ui, "/alpha");
    assert!(ui.input("settings-project-name", Input::Edit("Unsaved".into())));
    let Control::Button { action, .. } = &ui.node("settings-project-remove").unwrap().control
    else {
        panic!()
    };
    let old = action.clone();
    assert!(ui.input("settings-project-remove", Input::Activate));
    assert_eq!(ui.take_focus(), Some("script-cancel"));
    assert_eq!(
        ui.node("script-delete").unwrap().control.name(),
        "Confirm delete"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("settings-project-remove"));
    assert!(ui.take_requests().is_empty());
    assert_eq!(read(&path)["project_actions"], data["project_actions"]);
    assert!(ui.input("settings-project-remove", Input::Activate));
    assert!(ui.input("script-delete", Input::Activate));
    assert_eq!(ui.take_focus(), Some("settings-project-edit-1"));
    ui.dispatch(old);
    assert!(ui.node("script-delete").is_none());
    assert!(ui.node("settings-project-remove").is_none());
    assert!(ui.node("settings-project-preview-1").is_some());
    assert!(ui.input("settings-project-edit-1", Input::Activate));
    assert!(
        matches!(&ui.node("script-command").unwrap().control,Control::Field{value,..} if value.as_str()=="echo two")
    );
    assert!(ui.dismiss_dialog());
    assert!(
        matches!(&ui.node("settings-project-name").unwrap().control,Control::Field{value,..} if value.as_str()=="Unsaved")
    );
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(
        saved["project_actions"]["/alpha"],
        json!([data["project_actions"]["/alpha"][1]])
    );
    assert_eq!(saved["project_actions"][""], data["project_actions"][""]);
}

#[test]
fn many_project_commands_keep_the_keyboard_table_and_target_the_selected_row() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop-state.json");
    let mut data = workspace();
    let commands=(0..24).map(|i|json!({"id":i.to_string(),"name":format!("Command {i}"),"command":format!("echo {i}")})).collect::<Vec<_>>();
    data["project_actions"] =
        json!({"/alpha":commands,"":[{"name":"Shared","id":"last","command":"echo shared"}]});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(root.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    ui.resize(880., 680.);
    let table = "settings-project-actions";
    let first = ui.node(table).unwrap().selected.unwrap();
    assert!(ui.input(table, Input::Open(first + 24)));
    assert!(ui.node("settings-project-edit").is_none());
    assert!(ui.node("settings-project-selected").is_none());
    assert_eq!(
        ui.node("settings-project-run")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Run Shared")
    );
    assert!(ui.input(table, Input::Open(first + 17)));
    assert!(ui.input("settings-project-edit", Input::Activate));
    assert!(
        matches!(&ui.node("script-command").unwrap().control,Control::Field{value,..} if value.as_str()=="echo 17")
    );
    assert!(ui.input("script-name", Input::Edit("Updated".into())));
    assert!(ui.input("script-save", Input::Activate));
    assert_eq!(ui.take_focus(), Some(table));
    assert_eq!(
        ui.node("settings-project-edit")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Edit Updated")
    );
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["project_actions"]["/alpha"][17]["name"], "Updated");
    assert_eq!(saved["project_actions"][""], data["project_actions"][""]);
}
