use super::*;
use bruhs_os::temp::tempdir;

#[test]
fn preview_restores_real_chat_drafts_filter_and_new_threads() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let mut ui = Session::new(Preview::open("new chat", a.path()).unwrap(), 1280., 840.);
    assert!(ui.node("reply").is_some());
    assert!(ui.input("draft", Input::Edit("Review 🍊".into())));
    ui.dispatch(Action::NewThread {
        inherit_project: false,
    });
    assert_ne!(ui.model().app.current, "welcome");
    assert!(ui.input("draft", Input::Edit("こんにちは".into())));
    assert!(ui.input("filter", Input::Edit("Release".into())));
    ui.set_focus(Some("filter"));
    let saved = ui.model().snapshot(ui.focused()).unwrap();
    let mut next = Session::new(Preview::open(&saved, b.path()).unwrap(), 1280., 840.);
    assert_eq!(next.take_focus(), Some("filter"));
    assert_eq!(next.model().snapshot(Some("filter")).unwrap(), saved);
    let model = &next.model().app;
    assert_eq!(model.threads["welcome"].draft, "Review 🍊");
    assert_eq!(model.threads[&model.current].draft, "こんにちは");
    assert_eq!(model.query, "Release");
    assert!(model.live.is_none());
}

#[test]
fn preview_carries_task_changes_across_a_new_process_and_protects_dialogs() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let mut ui = Session::new(Preview::open("new tasks", a.path()).unwrap(), 1280., 840.);
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Check keyboard focus".into())));
    assert!(ui.model().snapshot(None).is_err());
    assert!(ui.input("task-title", Input::Activate));
    let saved = ui.model().snapshot(None).unwrap();
    assert!(saved.contains("Check keyboard focus"));
    let next = Session::new(Preview::open(&saved, b.path()).unwrap(), 1280., 840.);
    assert!(next.node("task-new").is_some());
    assert_eq!(next.model().snapshot(None).unwrap(), saved);
}

#[test]
fn preview_inspector_measures_each_real_screen() {
    for (screen, key) in [
        ("chat", "draft"),
        ("tasks", "task-new"),
        ("agenda", "agenda-new"),
    ] {
        let dir = tempdir().unwrap();
        let mut model = Preview::open(&format!("new {screen}"), dir.path()).unwrap();
        model.inspector = Some(inspect::Inspector::default());
        let mut ui = Session::new(model, 1280., 840.);
        assert!(ui.node(key).is_some(), "{screen}");
        assert!(ui.input("inspect-next", Input::Activate));
        assert!(ui.node("inspect-info").is_some());
    }
}

fn install(ui: &mut Session<Preview>, line: String) {
    ui.dispatch(Action::Preview(Event::Read(line)));
}

#[test]
fn preview_components_match_production_and_reject_partial_updates() {
    let original = compile_workspace::frame();
    assert_eq!(
        *workspace_views::codec::parse(&original).unwrap(),
        workspace_components::variants()
    );
    for invalid in [
        original.replace("workspace-v1", "workspace-v2"),
        original.replace("New thread", ""),
        original.replace("New event", "A\nB"),
        original.replace("New task", &"x".repeat(49)),
        original.replace("\t106\t", "\t999\t"),
        format!("{original}\textra"),
        original.rsplit_once('\t').unwrap().0.to_owned(),
    ] {
        assert!(
            workspace_views::codec::parse(&invalid).is_none(),
            "{invalid}"
        );
    }
}

#[test]
fn preview_swaps_the_dock_and_chat_in_place_with_focus_and_drafts() {
    let dir = tempdir().unwrap();
    let mut ui = Session::new(Preview::open("new chat", dir.path()).unwrap(), 1280., 840.);
    ui.set_focus(Some("draft"));
    let original = compile_workspace::frame();
    let updated = original
        .replace("\tfalse\tUsage", "\ttrue\tMetrics")
        .replacen("New thread", "Start", 1)
        .replace("New thread", "Keep writing")
        .replace("\t106\t1\t8\t", "\t116\t9\t8\t");
    assert!(ui.node("usage").unwrap().bounds.x < ui.node("settings").unwrap().bounds.x);
    let before = ui.node("draft").unwrap().bounds;
    install(&mut ui, updated);
    assert!(ui.node("usage").unwrap().bounds.x > ui.node("settings").unwrap().bounds.x);
    assert_eq!(ui.node("usage").unwrap().control.name(), "Metrics");
    assert_eq!(ui.node("new").unwrap().control.name(), "Start");
    assert!(ui.node("draft").unwrap().bounds.y < before.y);
    assert!(ui.input("draft", Input::Edit("Keep this 🍊".into())));
    assert_eq!(ui.node("new").unwrap().control.name(), "Keep writing");
    let snapshot = ui.model().snapshot(ui.focused()).unwrap();
    install(&mut ui, original.replace("\t121\t", "\t999\t"));
    assert_eq!(ui.node("new").unwrap().control.name(), "Keep writing");
    install(&mut ui, original);
    assert_eq!(ui.focused(), Some("draft"));
    assert_eq!(ui.model().snapshot(ui.focused()).unwrap(), snapshot);
    assert_eq!(ui.node("new").unwrap().control.name(), "New thread");
    assert!(ui.model().app.live.is_none());
}

#[test]
fn preview_reloads_tasks_and_agenda_without_dismissing_a_form() {
    let original = compile_workspace::frame();
    let updated = original
        .replace("+ New task", "Add task")
        .replace("New event", "Add event");
    for (screen, key, caption) in [
        ("tasks", "task-new", "Add task"),
        ("agenda", "agenda-new", "Add event"),
    ] {
        let dir = tempdir().unwrap();
        let mut ui = Session::new(
            Preview::open(&format!("new {screen}"), dir.path()).unwrap(),
            1280.,
            840.,
        );
        install(&mut ui, updated.clone());
        assert_eq!(ui.node(key).unwrap().control.name(), caption);
        assert!(ui.input(key, Input::Activate));
        if screen == "tasks" {
            assert!(ui.input("task-title", Input::Edit("Do not close".into())));
            install(&mut ui, original.clone());
            assert!(ui.model().snapshot(None).is_err());
            assert!(ui.input("task-title", Input::Activate));
            assert!(ui.model().snapshot(None).unwrap().contains("Do not close"));
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn preview_desktop_keeps_the_active_thread_on_update_rejection_and_detach() {
    let app = chat::build(
        "Sandbox".into(),
        None,
        "fake".into(),
        Box::new(|_| panic!("component updates must never submit a turn")),
    );
    let mut ui = Session::new(app, 1280., 840.);
    assert!(ui.input("draft", Input::Edit("Local draft".into())));
    ui.set_focus(Some("draft"));
    let original = ui.model().current.clone();
    let updated = compile_workspace::frame().replace("New thread", "Create chat");
    ui.dispatch(Action::ComponentUpdate(Some(format!("{updated}\n"))));
    ui.dispatch(Action::ComponentUpdate(Some("snapshot\n".into())));
    ui.dispatch(Action::ComponentUpdate(None));
    assert!(ui.model().live.is_some());
    assert_eq!(ui.node("new").unwrap().control.name(), "Create chat");
    assert_eq!(ui.model().current, original);
    assert_eq!(ui.model().threads[&original].draft, "Local draft");
    assert_eq!(ui.focused(), Some("draft"));
}
