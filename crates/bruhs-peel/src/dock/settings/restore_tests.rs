use peel::{Input, Session, Shortcut};
use std::fs;

#[test]
fn restore_requires_confirmation_and_survives_restart_after_one_write() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{
        "keybindings":[{"command":"thread.pin","key":"mod+r","context_id":"preserve","when":"composerFocus"},
            {"command":"thread.pin","key":"mod+u"},
            {"command":"future.action","key":"mod+shift+9","token":3},
            {"command":"thread.pin","key":"mod+t"},
            {"command":"chat.new","key":""},
            {"command":"thread.pin","key":"mod+v"}],
        "threads":[{"id":"active","title":"Active","project_name":"","messages":[]}]
    }"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(
        crate::open_workspace_copy(&source, &copy).unwrap(),
        1100.,
        760.,
    );
    let pin = Shortcut::character('p', true, false);
    assert!(!ui.shortcut(pin, Some("draft")));
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(
        ui.input("keyboard-restore", Input::Activate),
        "missing restore control"
    );
    assert_eq!(ui.take_focus(), Some("keyboard-restore-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("keyboard-restore"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(!ui.shortcut(pin, Some("draft")));
    ui.resize(650., 700.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.shortcut(
        Shortcut::character('f', false, false),
        Some("width-comfortable")
    ));
    assert!(ui.input("settings-search", Input::Edit("restore defaults".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert!(ui.input("keyboard-restore", Input::Activate));
    assert!(ui.input("keyboard-restore-confirm", Input::Activate));
    assert_eq!(ui.take_focus(), Some("keyboard-search"));
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
    let follow_up_writes = ui.take_requests().len();
    let state: serde_json::Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let bindings = state["keybindings"].as_array().unwrap();
    assert_eq!(bindings[0]["context_id"], "preserve");
    assert_eq!(bindings[0]["key"], "mod+shift+p");
    assert!(bindings[0].get("when").is_none());
    assert_eq!(
        bindings
            .iter()
            .filter(|b| b["command"] == "thread.pin")
            .count(),
        1,
        "partial shortcut reset after first write, pending writes = {follow_up_writes}"
    );
    assert_eq!(follow_up_writes, 0);
    assert_eq!(bindings[1]["command"], "future.action");
    assert_eq!(bindings[1]["token"], 3);
    assert_eq!(
        bindings
            .iter()
            .filter(|b| b["command"] == "chat.new")
            .count(),
        3
    );
    assert!(ui.dismiss_dialog());
    assert!(!ui.shortcut(Shortcut::character('r', false, false), Some("draft")));
    assert!(ui.shortcut(pin, Some("draft")));
    let mut reopened = Session::new(crate::snapshot::open_snapshot(&copy).unwrap(), 1100., 760.);
    assert!(reopened.shortcut(pin, Some("draft")));
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn stale_confirmation_does_not_reset_or_write_shortcuts() {
    use super::{edit, Edit, Sidebar};
    let mut ui = Session::new(Sidebar::fixture(), 1100., 760.);
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.delay().is_some()));
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(
        ui.node("keyboard-restore").is_none(),
        "default shortcuts have nothing to restore"
    );
    assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-remove", Input::Activate));
    ui.take_requests();
    let custom = ui.model().keybindings.rules().clone();
    assert!(ui.input("keyboard-restore", Input::Activate));
    assert!(ui.input("keyboard-restore-cancel", Input::Activate));
    ui.dispatch(edit(Edit::ConfirmRestore));
    assert!(ui.node("keyboard-search").is_some());
    assert!(std::sync::Arc::ptr_eq(
        &custom,
        ui.model().keybindings.rules()
    ));
    assert!(ui.input("keyboard-new", Input::Activate));
    assert!(ui.node("keyboard-restore").is_none());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("keyboard-restore").is_some());
    assert!(ui.take_requests().is_empty());
}
