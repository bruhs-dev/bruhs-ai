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

fn edit_binding(query: &str) -> Session<super::Sidebar> {
    let mut ui = Session::new(super::Sidebar::fixture(), 1100., 760.);
    ui.take_requests();
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit(query.into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    ui
}

fn field<'a>(ui: &'a Session<super::Sidebar>, key: &str) -> &'a str {
    let peel::Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!("expected shortcut field")
    };
    value
}

#[test]
fn keyboard_graphical_conditions_preserve_nested_negation_and_dispatch_only_matching_chords() {
    let mut ui = edit_binding("Toggle sidebar");
    assert!(ui.input("keyboard-add", Input::Activate));
    assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
    assert!(ui.input(
        "keyboard-when",
        Input::Edit("isDesktop && !(composerFocus || terminalFocus)".into())
    ));
    assert!(
        ui.input("keyboard-builder", Input::Activate),
        "The shortcut editor has no condition builder"
    );
    assert!(ui.input("keyboard-when-variable-3", Input::Activate));
    assert_eq!(ui.take_focus(), Some("keyboard-variable-search"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("keyboard-when-variable-3"));
    assert!(ui.input("keyboard-when-variable-3", Input::Activate));
    assert!(ui.input(
        "keyboard-variable-search",
        Input::Edit("turnRunning".into())
    ));
    assert!(ui.input("keyboard-variable-search", Input::Activate));
    assert_eq!(
        field(&ui, "keyboard-when"),
        "isDesktop && !(turnRunning || terminalFocus)"
    );
    assert!(ui.input("keyboard-when-operator-2", Input::Activate));
    assert_eq!(
        field(&ui, "keyboard-when"),
        "isDesktop && !(turnRunning && terminalFocus)"
    );
    assert!(ui.input("keyboard-when-remove-3", Input::Activate));
    assert_eq!(field(&ui, "keyboard-when"), "isDesktop && !terminalFocus");
    assert!(ui.input("keyboard-when-variable-2", Input::Activate));
    assert!(ui.input(
        "keyboard-variable-search",
        Input::Edit("composerFocus".into())
    ));
    assert!(ui.input("keyboard-variable-search", Input::Activate));
    assert!(ui.input("keyboard-when-negate-2", Input::Activate));
    assert_eq!(field(&ui, "keyboard-when"), "isDesktop && composerFocus");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("keyboard-builder"));
    assert_eq!(field(&ui, "keyboard-key"), "mod+r");
    assert!(ui.input("keyboard-save", Input::Activate));
    assert!(ui.dismiss_dialog());
    let custom = Shortcut::character('r', false, false);
    assert!(!ui.shortcut(custom, Some("threads")));
    assert!(ui.shortcut(custom, Some("draft")));
    assert!(ui.node("threads").is_none());
    assert!(ui.shortcut(Shortcut::character('b', false, false), Some("draft")));
    assert!(ui.node("threads").is_some());
}

#[test]
fn keyboard_alternate_picker_opens_the_exact_binding_and_keeps_unsaved_edits() {
    let mut ui = edit_binding("chat.new");
    assert!(
        ui.input("keyboard-alternates", Input::Activate),
        "Alternate bindings cannot be chosen directly"
    );
    assert_eq!(ui.take_focus(), Some("keyboard-alternate-list"));
    assert!(ui.input("keyboard-alternate-list", Input::Down));
    assert!(ui.input("keyboard-alternate-list", Input::Down));
    assert!(ui.input("keyboard-alternate-list", Input::Activate));
    assert_eq!(field(&ui, "keyboard-key"), "mod+shift+o");
    assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
    assert!(!ui.input("keyboard-next", Input::Activate));
    assert!(!ui.input("keyboard-add", Input::Activate));
    assert_eq!(field(&ui, "keyboard-key"), "mod+r");
    assert!(ui.input("keyboard-save", Input::Activate));
    let keys: Vec<_> = ui
        .model()
        .keybindings
        .rules()
        .iter()
        .filter(|r| r.command == "chat.new")
        .map(|r| r.key.as_str())
        .collect();
    assert_eq!(keys, ["mod+n", "mod+shift+n", "mod+r"]);
}

#[test]
fn keyboard_reload_preserves_an_unsaved_draft_and_rejects_a_changed_binding() {
    use super::super::{
        action,
        keyboard::{Edit, KeymapDisk, KeymapJob},
        Event,
    };
    let mut ui = edit_binding("Toggle sidebar");
    assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
    let local = ui.model().keybindings.rules().clone();
    let mut next = local.as_ref().clone();
    next.reverse();
    let reload = |ui: &mut Session<super::Sidebar>, rules| {
        ui.dispatch(action(Event::Keyboard(Edit::Synced {
            job: KeymapJob::Reload,
            edits: 0,
            local: ui.model().keybindings.rules().clone(),
            result: Ok(KeymapDisk::Changed(rules)),
        })));
    };
    reload(&mut ui, next.clone());
    assert!(
        ui.node("keyboard-key").is_some(),
        "An outside keymap reload silently discarded the active draft"
    );
    assert_eq!(field(&ui, "keyboard-key"), "mod+r");
    next.iter_mut()
        .find(|r| r.command == "sidebar.toggle")
        .unwrap()
        .key = "mod+y".into();
    reload(&mut ui, next.clone());
    assert_eq!(field(&ui, "keyboard-key"), "mod+r");
    assert!(ui.node("keyboard-stale").is_some());
    assert!(!ui.input("keyboard-save", Input::Activate));
    assert!(!ui.input("keyboard-remove", Input::Activate));
    assert!(ui.input("keyboard-cancel", Input::Activate));
    assert_eq!(*ui.model().keybindings.rules().as_ref(), next);
    assert!(ui.dismiss_dialog());
    assert!(!ui.shortcut(Shortcut::character('r', false, false), Some("draft")));
    assert!(ui.shortcut(Shortcut::character('y', false, false), Some("draft")));
}
