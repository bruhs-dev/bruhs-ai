use super::*;
use crate::model_picker::Access;
use bruhs_models::agent::{AgentProvider, PermissionMode};
use std::path::Path;

fn options(ui: &Session<impl App>) -> Vec<(u64, String, Option<String>, bool)> {
    let Control::List { rows, .. } = &ui.node("model-options").unwrap().control else {
        panic!("expected model settings")
    };
    rows.items()
        .iter()
        .map(|item| {
            (
                item.id,
                item.label.to_string(),
                item.detail.as_deref().map(str::to_owned),
                item.trailing.as_deref() == Some("✓"),
            )
        })
        .collect()
}

fn open_picker(ui: &mut Session<impl App>) {
    assert!(ui.input("model", Input::Activate));
    for request in ui.take_requests() {
        if let Some(done) = request.run() {
            ui.complete(done);
        }
    }
}

fn pick(ui: &mut Session<impl App>, label: &str) {
    open_picker(ui);
    let id = options(ui)
        .into_iter()
        .find(|(_, l, _, _)| l == label)
        .unwrap()
        .0;
    assert!(ui.input("model-options", Input::Open(id)));
    assert!(ui.dismiss_dialog());
}

fn finish(log: &Log, index: usize, ui: &mut Session<impl App>) {
    log.borrow()[index].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
}

fn sent(log: &Log, index: usize) -> PermissionMode {
    log.borrow()[index].borrow().request.permission_mode
}

fn chip(ui: &Session<impl App>) -> Option<String> {
    ui.node("access-mode").map(|n| n.control.name().to_owned())
}

fn modes(ui: &Session<Sidebar>) -> Vec<PermissionMode> {
    let model = ui.model();
    let live = model.live.as_ref().unwrap();
    model
        .ids
        .iter()
        .map(|id| live.access_for(&model.threads[id]).mode())
        .collect()
}

#[test]
fn a_project_override_runs_its_own_mode_until_the_menu_changes_every_thread() {
    let (mut model, log) = test_model(None);
    let first = model.current.clone();
    model.threads.get_mut(&first).unwrap().access_override =
        Some(Access::from_mode(PermissionMode::BypassPermissions));
    let mut ui = Session::new(model, 1280., 740.);
    assert_eq!(chip(&ui).as_deref(), Some("Full access"));
    send(&mut ui, "scoped");
    assert_eq!(sent(&log, 0), PermissionMode::BypassPermissions);
    finish(&log, 0, &mut ui);
    ui.dispatch(Action::NewThread {
        inherit_project: false,
    });
    assert_ne!(ui.model().current, first);
    assert_eq!(chip(&ui), None);
    send(&mut ui, "window");
    assert_eq!(sent(&log, 1), PermissionMode::Default);
    assert!(ui.node("notice").is_none());
    assert_eq!(chip(&ui), None);
    finish(&log, 1, &mut ui);
    assert_eq!(
        modes(&ui),
        [PermissionMode::BypassPermissions, PermissionMode::Default]
    );
    pick(&mut ui, "Accept edits");
    assert_eq!(
        modes(&ui),
        [PermissionMode::AcceptEdits, PermissionMode::AcceptEdits]
    );
    assert!(no_overrides(&ui));
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(ui.model().current, first);
    assert_eq!(chip(&ui).as_deref(), Some("Accept edits"));
    send(&mut ui, "followed");
    assert_eq!(sent(&log, 2), PermissionMode::AcceptEdits);
}

#[test]
fn planning_in_an_override_thread_keeps_the_others_until_build() {
    let (mut model, log) = test_model(None);
    let first = model.current.clone();
    model.threads.get_mut(&first).unwrap().access_override =
        Some(Access::from_mode(PermissionMode::Plan));
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: false,
    });
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(ui.model().current, first);
    pick(&mut ui, "Full access");
    assert_eq!(
        modes(&ui),
        [PermissionMode::Plan, PermissionMode::Default],
        "a choice while planning only changes where Build returns"
    );
    assert_eq!(chip(&ui).as_deref(), Some("Plan"));
    pick(&mut ui, "Build");
    assert_eq!(
        modes(&ui),
        [
            PermissionMode::BypassPermissions,
            PermissionMode::BypassPermissions
        ]
    );
    send(&mut ui, "built");
    assert_eq!(sent(&log, 0), PermissionMode::BypassPermissions);
}

fn no_overrides(ui: &Session<Sidebar>) -> bool {
    ui.model()
        .threads
        .values()
        .all(|t| t.access_override.is_none())
}

#[test]
fn picking_the_checked_mode_makes_it_the_window_mode_for_every_thread() {
    let (mut model, _) = test_model(None);
    let first = model.current.clone();
    model.threads.get_mut(&first).unwrap().access_override =
        Some(Access::from_mode(PermissionMode::BypassPermissions));
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: false,
    });
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(ui.model().current, first);
    pick(&mut ui, "Full access");
    assert_eq!(
        modes(&ui),
        [
            PermissionMode::BypassPermissions,
            PermissionMode::BypassPermissions
        ]
    );
    assert!(no_overrides(&ui));

    let (mut model, _) = test_model(None);
    let first = model.current.clone();
    model.threads.get_mut(&first).unwrap().access_override =
        Some(Access::from_mode(PermissionMode::BypassPermissions));
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: false,
    });
    assert_ne!(ui.model().current, first);
    pick(&mut ui, "Default");
    assert_eq!(
        modes(&ui),
        [PermissionMode::Default, PermissionMode::Default],
        "a window thread's checked mode also clears the other threads' overrides"
    );
    assert!(no_overrides(&ui));
}

#[test]
fn antigravity_says_it_needs_full_access_until_it_has_it() {
    let (mut model, _) = test_model(None);
    let current = model.current.clone();
    let id = AgentProvider::Antigravity.default_model().unwrap();
    model.threads.get_mut(&current).unwrap().model = crate::model_picker::Selection::new(id.into());
    let mut ui = Session::new(model, 1280., 740.);
    let notice = |ui: &Session<Sidebar>| ui.node("notice").unwrap().control.name().to_owned();
    for label in ["Default", "Accept edits", "Plan"] {
        pick(&mut ui, label);
        let text = notice(&ui);
        assert!(text.contains("Needs Full access"), "{label}: {text}");
    }
    pick(&mut ui, "Build");
    pick(&mut ui, "Full access");
    assert_eq!(chip(&ui).as_deref(), Some("Full access"));
    assert_eq!(notice(&ui), "In memory");
}

#[test]
fn access_rows_describe_the_current_threads_runtime() {
    for provider in [
        AgentProvider::OpenCode,
        AgentProvider::Antigravity,
        AgentProvider::Codex,
    ] {
        let (mut model, _) = test_model(None);
        let current = model.current.clone();
        let id = provider.default_model().unwrap();
        model.threads.get_mut(&current).unwrap().model =
            crate::model_picker::Selection::new(id.into());
        let mut ui = Session::new(model, 1280., 740.);
        open_picker(&mut ui);
        let rows = options(&ui);
        for mode in [
            PermissionMode::Default,
            PermissionMode::AcceptEdits,
            PermissionMode::BypassPermissions,
        ] {
            let detail = rows
                .iter()
                .find(|(_, label, _, _)| label == mode.label())
                .and_then(|(_, _, detail, _)| detail.clone());
            assert_eq!(
                detail.as_deref(),
                Some(mode.description(Some(provider))),
                "{provider:?} {mode:?}"
            );
        }
    }
}

fn recovering(dir: &Path) -> (Session<Sidebar>, Log) {
    let log = Log::default();
    let calls = log.clone();
    let initial = with_setup(
        Some(dir),
        "codex/test".into(),
        |_| Ok(bruhs_models::delivery::writer_catalog::WriterCatalog::saved_model_metadata()),
        None,
        move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            calls.borrow_mut().push(producer.clone());
            Box::new(Stream(producer)) as Box<dyn Turn>
        },
    )
    .unwrap();
    let sidebar = super::recovery::open(initial, dir).unwrap();
    (Session::new(sidebar, 1280., 740.), log)
}

fn checkpoint(dir: &Path) -> std::path::PathBuf {
    std::fs::read_dir(dir.join("peel"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap()
}

fn rewrite(dir: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let path = checkpoint(dir);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut saved);
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
}

fn two_saved_threads(dir: &Path) {
    let (mut ui, _) = recovering(dir);
    assert!(ui.input("draft", Input::Edit("one".into())));
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert!(ui.input("draft", Input::Edit("two".into())));
    drop(ui);
}

#[test]
fn an_old_checkpoint_restores_the_window_mode_on_every_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    two_saved_threads(dir.path());
    rewrite(dir.path(), |saved| {
        saved["peel_access"] = serde_json::json!({"mode":"acceptEdits"});
        for thread in saved["threads"].as_array_mut().unwrap() {
            assert!(thread.get("access").is_none());
        }
    });
    let (mut ui, log) = recovering(dir.path());
    assert_eq!(
        modes(&ui),
        [PermissionMode::AcceptEdits, PermissionMode::AcceptEdits]
    );
    send(&mut ui, "sent");
    assert_eq!(sent(&log, 0), PermissionMode::AcceptEdits);
}

#[test]
fn a_saved_override_reopens_on_its_thread_and_a_menu_change_clears_it() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    two_saved_threads(dir.path());
    rewrite(dir.path(), |saved| {
        saved["threads"][0]["access"] = serde_json::json!({"mode":"plan","plan_return":"plan"});
    });
    let (mut ui, log) = recovering(dir.path());
    let first = ui.model().ids[0].clone();
    assert_eq!(
        ui.model().threads[&first]
            .access_override
            .map(Access::chosen),
        Some(PermissionMode::Default),
        "a saved override is sanitized"
    );
    assert_eq!(modes(&ui), [PermissionMode::Plan, PermissionMode::Default]);
    let first_key = ui.model().threads[&first].key;
    assert!(ui.input("threads", Input::Open(first_key)));
    send(&mut ui, "plan");
    assert_eq!(sent(&log, 0), PermissionMode::Plan);
    finish(&log, 0, &mut ui);
    drop(ui);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(checkpoint(dir.path())).unwrap()).unwrap();
    let kept = saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t.get("access").is_some())
        .count();
    assert_eq!(kept, 1);
    let (mut ui, _) = recovering(dir.path());
    assert!(ui.input("threads", Input::Open(first_key)));
    pick(&mut ui, "Build");
    assert_eq!(
        modes(&ui),
        [PermissionMode::Default, PermissionMode::Default]
    );
    drop(ui);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(checkpoint(dir.path())).unwrap()).unwrap();
    assert!(saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t.get("access").is_none()));
}

#[test]
fn composer_status_uses_the_transcript_during_a_live_reply() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, log) = recovering(dir.path());
    assert!(ui.node("notice").is_none());
    send(&mut ui, "Write a test");
    let check = |ui: &Session<Sidebar>| {
        assert!(ui
            .node("working-status")
            .unwrap()
            .control
            .name()
            .starts_with("Working"));
        assert!(
            ui.node("notice").is_none(),
            "active turn duplicates the working row above the composer"
        );
        assert!(ui.node("model").is_some());
    };
    check(&ui);
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Text("First line".into()));
    ui.poll_local(|| {});
    for width in [1280., 640., 390., 1280.] {
        ui.resize(width, 740.);
        check(&ui);
    }
    let running = ui.node("reply").unwrap().bounds.height;
    send(&mut ui, "Second task");
    check(&ui);
    assert!(ui.node("queued").is_some());
    assert!(ui.input("send", Input::Activate));
    assert!(ui.node("working-status").is_none());
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Queue paused"));
    assert!(ui.node("queued").is_some());
    assert!(ui.node("reply").unwrap().bounds.height < running);
}
