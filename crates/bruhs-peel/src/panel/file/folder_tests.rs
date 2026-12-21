use super::{
    tests::{folder, job, model, row, run, Host},
    *,
};
use crate::panel::Snapshot;
use bruhs_models::logic::editor;
use peel::{Input, Session, Shortcut};
use std::{
    future::Future,
    pin::Pin,
    sync::{atomic::Ordering, Mutex},
};

#[derive(Default)]
struct Editors {
    launches: Mutex<Vec<(String, String)>>,
    empty: bool,
}

impl Backend for Editors {
    fn editors(&self) -> Vec<&'static editor::EditorDefinition> {
        if self.empty {
            return Vec::new();
        }
        ["cursor", "zed"]
            .map(|id| editor::editor_by_id(id).unwrap())
            .into()
    }
    fn open_folder(&self, root: &str, id: &str) -> Result<&'static str, String> {
        self.launches.lock().unwrap().push((root.into(), id.into()));
        Ok(editor::editor_by_id(id).unwrap().label)
    }
    fn supports_system_terminal(&self) -> bool {
        true
    }
    fn open_system_terminal(&self, root: Option<&str>) -> Result<(), String> {
        self.launches
            .lock()
            .unwrap()
            .push((root.unwrap_or("home").into(), "Terminal".into()));
        Ok(())
    }
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        unreachable!()
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn app(host: &Arc<Host>, editors: &Arc<Editors>) -> Sidebar {
    let mut app = model(host);
    app.panel.service = Some(editors.clone());
    app.panel.editor_id = Some("cursor".into());
    app.panel.folder_opener = Some("zed".into());
    app
}

fn worktree(host: &Arc<Host>, editors: &Arc<Editors>) -> Session<Sidebar> {
    let mut app = app(host, editors);
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .place_on(folder("worktree"), Some("feature".into()));
    let mut ui = Session::new(app, 1280., 740.);
    run(&mut ui, "folder-editors");
    assert!(ui.input("details-toggle", Input::Activate));
    ui
}

#[test]
fn thread_details_editor_opens_the_active_worktree_and_remembers_both_choices() {
    let host = Arc::new(Host::default());
    let editors = Arc::new(Editors::default());
    let mut ui = worktree(&host, &editors);
    let primary = ui.node("detail-open-editor").unwrap();
    assert_eq!(primary.control.name(), "Open in Zed");
    assert!(
        primary.bounds.x + primary.bounds.width
            <= ui.node("detail-editor-picker").unwrap().bounds.x
    );
    assert!(ui.input("detail-open-editor", Input::Activate));
    run(&mut ui, "open-checkout");
    assert_eq!(ui.node("notice").unwrap().control.name(), "Opened in Zed");
    assert_eq!(ui.model().panel.editor_id.as_deref(), Some("cursor"));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-editor-picker", Input::Activate));
    assert!(ui.input("detail-editors", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("detail-editor-picker"));
    assert!(ui.input("detail-editor-picker", Input::Activate));
    let id = row(&ui, "detail-editors");
    assert!(ui.input("detail-editors", Input::Open(id)));
    assert!(ui.node("detail-open-editor").is_none());
    assert_eq!(ui.model().panel.editor_id.as_deref(), Some("cursor"));
    assert_eq!(ui.model().panel.folder_opener.as_deref(), Some("cursor"));
    run(&mut ui, "open-checkout");
    assert_eq!(
        *editors.launches.lock().unwrap(),
        vec![
            (folder("worktree"), "zed".into()),
            (folder("worktree"), "cursor".into())
        ]
    );
    assert_eq!(host.verified.load(Ordering::Relaxed), 2);
}

#[test]
fn thread_details_editor_rechecks_registration_and_trust_before_launch() {
    for removed in [false, true] {
        let host = Arc::new(Host::default());
        let editors = Arc::new(Editors::default());
        let mut ui = worktree(&host, &editors);
        assert!(ui.input("detail-open-editor", Input::Activate));
        host.removed.store(removed, Ordering::Relaxed);
        host.deny_project.store(!removed, Ordering::Relaxed);
        run(&mut ui, "open-checkout");
        assert!(ui
            .node("notice")
            .unwrap()
            .control
            .name()
            .contains(if removed { "removed" } else { "Trust" }));
        assert!(editors.launches.lock().unwrap().is_empty());
    }
}

#[test]
fn thread_details_editor_invalidates_a_pending_launch_and_late_feedback() {
    for started in [false, true] {
        let host = Arc::new(Host::default());
        let editors = Arc::new(Editors::default());
        let mut ui = worktree(&host, &editors);
        assert!(ui.input("detail-open-editor", Input::Activate));
        let previous = ui.model().current.clone();
        let pending = job(&mut ui, "open-checkout");
        let switch = || Action::NewThread {
            inherit_project: true,
        };
        if !started {
            ui.dispatch(switch());
        }
        let ready = pending.run().unwrap();
        if started {
            ui.dispatch(switch());
        }
        assert_ne!(previous, ui.model().current);
        let notice = |ui: &Session<Sidebar>| {
            ui.node("notice")
                .map(|node| node.control.name().to_string())
        };
        let before = notice(&ui);
        assert!(ui.complete(ready));
        assert_eq!(editors.launches.lock().unwrap().len(), usize::from(started));
        assert_eq!(
            notice(&ui),
            before,
            "late editor feedback replaced the new thread status"
        );
    }
}

#[test]
fn thread_details_editor_shortcut_waits_for_discovery_and_uses_the_file_preference() {
    let host = Arc::new(Host::default());
    let editors = Arc::new(Editors::default());
    let mut model = app(&host, &editors);
    model.appearance = crate::appearance::Desktop::from_saved(
        &serde_json::json!({"thread_details":{"open_in":false}}),
    );
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    assert!(ui.shortcut(Shortcut::character('o', false, false), Some("draft")));
    run(&mut ui, "folder-editors");
    run(&mut ui, "open-checkout");
    assert_eq!(
        *editors.launches.lock().unwrap(),
        vec![(folder("project"), "cursor".into())]
    );
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.node("detail-open-editor").is_none());
}

#[test]
fn thread_details_editor_no_installed_apps_hides_both_actions() {
    let host = Arc::new(Host::default());
    let editors = Arc::new(Editors {
        empty: true,
        ..Default::default()
    });
    let ui = worktree(&host, &editors);
    assert!(ui.node("detail-open-editor").is_none());
    assert!(ui.node("detail-editor-picker").is_none());
}

#[test]
fn apple_palette_open_project_in_editor_uses_worktree_and_rechecks_trust() {
    for deny in [false, true] {
        let host = Arc::new(Host::default());
        let editors = Arc::new(Editors::default());
        let mut app = app(&host, &editors);
        app.threads
            .get_mut(&app.current)
            .unwrap()
            .reply
            .place_on(folder("worktree"), Some("feature".into()));
        let mut ui = Session::new(app, 1280., 740.);
        run(&mut ui, "folder-editors");
        assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
        assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
        assert!(ui.input(
            "command-query",
            Input::Edit("Open project in editor".into())
        ));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing project editor action"
        );
        assert_eq!(ui.take_focus(), Some("draft"));
        host.deny_project.store(deny, Ordering::Relaxed);
        run(&mut ui, "open-checkout");
        assert_eq!(ui.model().threads[&ui.model().current].draft, "keep 🍊");
        if deny {
            assert!(editors.launches.lock().unwrap().is_empty());
            assert!(ui.node("notice").unwrap().control.name().contains("Trust"));
        } else {
            assert_eq!(
                *editors.launches.lock().unwrap(),
                [(folder("worktree"), "cursor".into())]
            );
        }
    }
}

#[test]
fn apple_palette_system_terminal_rechecks_worktree_trust_without_changing_editors() {
    for deny in [false, true] {
        let host = Arc::new(Host::default());
        let editors = Arc::new(Editors {
            empty: true,
            ..Default::default()
        });
        let mut app = app(&host, &editors);
        app.threads
            .get_mut(&app.current)
            .unwrap()
            .reply
            .place_on(folder("worktree"), Some("feature".into()));
        let mut ui = Session::new(app, 1280., 740.);
        run(&mut ui, "folder-editors");
        assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
        assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
        assert!(ui.input(
            "command-query",
            Input::Edit("Open in system Terminal".into())
        ));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing system terminal action"
        );
        assert_eq!(ui.take_focus(), Some("draft"));
        host.deny_project.store(deny, Ordering::Relaxed);
        run(&mut ui, "open-checkout");
        if deny {
            assert!(editors.launches.lock().unwrap().is_empty());
            assert!(ui.node("notice").unwrap().control.name().contains("Trust"));
        } else {
            assert_eq!(
                *editors.launches.lock().unwrap(),
                [(folder("worktree"), "Terminal".into())]
            );
        }
        assert_eq!(ui.model().threads[&ui.model().current].draft, "keep 🍊");
        assert_eq!(ui.model().panel.editor_id.as_deref(), Some("cursor"));
        assert_eq!(ui.model().panel.folder_opener.as_deref(), Some("zed"));
    }
}

#[test]
fn apple_palette_system_terminal_uses_the_host_home_without_forwarding_saved_paths() {
    let editors = Arc::new(Editors::default());
    let mut app = crate::chat::build(
        String::new(),
        Some("/synthetic/home".into()),
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    assert!(app.threads[&app.current].project.is_none());
    app.panel.service = Some(editors.clone());
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input(
        "command-query",
        Input::Edit("Open in system Terminal".into())
    ));
    assert!(ui.input("command-query", Input::Activate));
    run(&mut ui, "open-checkout");
    assert_eq!(
        *editors.launches.lock().unwrap(),
        [("home".into(), "Terminal".into())]
    );
}

#[test]
fn apple_palette_system_terminal_cancels_pending_launch_when_thread_changes() {
    let host = Arc::new(Host::default());
    let editors = Arc::new(Editors::default());
    let mut ui = Session::new(app(&host, &editors), 1280., 740.);
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input(
        "command-query",
        Input::Edit("Open in system Terminal".into())
    ));
    assert!(ui.input("command-query", Input::Activate));
    let pending = job(&mut ui, "open-checkout");
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    let before = ui.node("notice").map(|node| node.control.name().to_owned());
    assert!(ui.complete(pending.run().unwrap()));
    assert!(editors.launches.lock().unwrap().is_empty());
    assert_eq!(
        ui.node("notice").map(|node| node.control.name().to_owned()),
        before
    );
}

#[test]
fn apple_api_client_project_mode_imports_curl_for_review_without_sending() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Keep my report".into())));
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    assert!(
        ui.input("api-mode", Input::Activate),
        "missing API project mode"
    );
    run(&mut ui, "api-read");
    assert!(ui.input("api-import", Input::Activate));
    assert!(ui.input(
        "api-curl",
        Input::Edit("curl https://orchard.invalid/fruit".into())
    ));
    assert!(ui.input("api-import-confirm", Input::Activate));
    assert!(ui.input("api-send", Input::Activate));
    let peel::Control::Document { text, .. } = &ui.node("api-review-text").unwrap().control else {
        panic!("missing review")
    };
    assert!(text.text().contains("GET https://orchard.invalid/fruit"));
    assert!(ui.dismiss_dialog());
    assert!(ui.take_requests().is_empty());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep my report"
    );
}

#[test]
fn apple_project_data_focus_returns_to_the_last_panel_control() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    let f6 = |shift| Shortcut {
        key: peel::ShortcutKey::Function(6),
        primary: false,
        shift,
        alt: false,
    };
    for key in ["databases-mode", "files-mode", "api-mode"] {
        assert!(ui.shortcut(f6(false), Some(key)));
        assert_eq!(
            ui.take_focus(),
            Some("filter"),
            "project data was treated as chat content"
        );
        assert!(ui.shortcut(f6(true), Some("filter")));
        assert_eq!(ui.take_focus(), Some(key));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn apple_device_settings_loads_access_without_scanning_or_granting() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1260., 780.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Orchard notes".into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(
        ui.input("settings-devices", Input::Activate),
        "missing Devices settings"
    );
    run(&mut ui, "settings-device-read");
    assert!(ui.node("settings-agent-device-access").is_some());
    assert!(!ui.input("device-settings-scan", Input::Activate));
    assert!(ui.node("device-list").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Orchard notes"
    );
}

#[test]
#[cfg(target_os = "macos")]
fn apple_linked_projects_picker_waits_for_refresh_and_returns_to_the_local_draft() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1250., 800.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Local report".into())));
    ui.dispatch(Action::Projects);
    assert!(
        ui.input("linked-projects", Input::Activate),
        "missing linked project recovery"
    );
    assert!(ui.node("linked-refresh").is_some());
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("linked-read")));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("project-filter").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Local report"
    );
}
