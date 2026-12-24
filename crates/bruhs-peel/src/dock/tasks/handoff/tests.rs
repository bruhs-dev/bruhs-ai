use super::*;
use crate::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_models::EpochMs;
use peel::{App, Control, Input, Session};
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    mismatched: bool,
    origin: Option<&'static str>,
    prepared: Mutex<Vec<WorkItemHandoffRequest>>,
    opened: Mutex<Vec<ThreadId>>,
    checks: Mutex<Vec<String>>,
    run: Option<(ThreadId, String)>,
    fail: Option<String>,
}

impl WorkbenchHost for Fake {
    fn app_url(&self) -> Option<url::Url> {
        url::Url::parse(
            self.origin
                .unwrap_or("http://127.0.0.1:39117/api/workbench/ui"),
        )
        .ok()
    }

    fn prepare(&self, request: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        self.prepared.lock().unwrap().push(request.clone());
        if let Some(error) = &self.fail {
            return Err(error.clone());
        }
        let mut request = request.clone();
        if self.mismatched {
            request.item.title.push_str(" from another copy");
        }
        Ok(WorkItemHandoff {
            id: handoff_id(),
            request,
            created_at: EpochMs::now(),
            started: None,
        })
    }

    fn latest_run(&self, item_id: &str) -> Result<Option<(ThreadId, String)>, String> {
        self.checks.lock().unwrap().push(item_id.to_owned());
        match &self.fail {
            Some(error) => Err(error.clone()),
            None => Ok(self.run.clone()),
        }
    }

    fn open(&self, id: &ThreadId) -> Result<(), String> {
        self.opened.lock().unwrap().push(id.clone());
        Ok(())
    }
}

fn handoff_id() -> ThreadId {
    ThreadId::try_from("handoff-1".to_owned()).unwrap()
}

fn run_id() -> ThreadId {
    ThreadId::try_from("run-7".to_owned()).unwrap()
}

fn window(host: Option<Arc<Fake>>) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.board.handoff.host = host.map(|host| host as Arc<dyn WorkbenchHost>);
    Session::new(model, 1280., 1100.)
}

fn open_task<M: App>(ui: &mut Session<M>) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.node("task-detail-title").is_some(), "docked task panel");
}

fn enabled<M: App>(ui: &Session<M>, key: &str) -> bool {
    let Control::Button { enabled, .. } = &ui.node(key).expect(key).control else {
        panic!("{key} is not a button")
    };
    *enabled
}

fn name<M: App>(ui: &Session<M>, key: &str) -> String {
    ui.node(key).expect(key).control.name().to_string()
}

fn settle<M: App>(ui: &mut Session<M>) {
    for _ in 0..8 {
        let requests = ui.take_requests();
        if requests.is_empty() {
            return;
        }
        for request in requests {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

fn saved_desktop(host: Arc<Fake>) -> (bruhs_os::temp::TempDir, Session<impl App>) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files).with_workbench(SharedFake(host));
    let app = desktop_with_files(
        Some(dir.path()),
        None,
        "codex/fixture".into(),
        |_| panic!("unexpected catalog request"),
        None,
        services,
        |_| panic!("unexpected turn"),
    )
    .unwrap();
    (dir, Session::new(app, 1280., 1100.))
}

struct SharedFake(Arc<Fake>);

impl WorkbenchHost for SharedFake {
    fn app_url(&self) -> Option<url::Url> {
        self.0.app_url()
    }
    fn prepare(&self, request: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        self.0.prepare(request)
    }
    fn latest_run(&self, item_id: &str) -> Result<Option<(ThreadId, String)>, String> {
        self.0.latest_run(item_id)
    }
    fn open(&self, id: &ThreadId) -> Result<(), String> {
        self.0.open(id)
    }
}

#[test]
fn offline_windows_without_workbench_show_no_handoff() {
    let mut ui = window(None);
    open_task(&mut ui);
    for key in [REVIEW, STATUS, "task-agent-note", "task-agent-save-first"] {
        assert!(ui.node(key).is_none(), "{key} needs a Workbench host");
    }
}

#[test]
fn handoff_sits_between_title_and_description_in_desktop_order() {
    let mut ui = window(Some(Arc::new(Fake::default())));
    open_task(&mut ui);
    let y = |key| ui.node(key).expect(key).bounds.y;
    let title = ui.node("task-detail-title").unwrap().bounds;
    assert_eq!(y(REVIEW), title.y + title.height + 16.);
    assert_eq!(y(STATUS), y(REVIEW) + 36.);
    assert_eq!(y("task-agent-note"), y(STATUS) + 36.);
    assert_eq!(y("task-agent-save-first"), y("task-agent-note") + 44.);
    assert_eq!(y("task-body"), y("task-agent-save-first") + 42. + 16. + 28.);
    assert_eq!(
        ui.node(REVIEW).unwrap().bounds.width,
        f64::from(panel::CONTENT)
    );
    assert_eq!(
        ui.node(REVIEW).unwrap().bounds.x,
        ui.node("task-detail-title").unwrap().bounds.x
    );
    assert_eq!(
        name(&ui, "task-agent-note"),
        "Choose a project, model and access in\nWorkbench before starting."
    );
    assert_eq!(
        ui.node("task-agent-note")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Choose a project, model and access in Workbench before starting.")
    );
}

#[test]
fn memory_only_windows_ask_to_save_before_preparing() {
    let host = Arc::new(Fake::default());
    let mut ui = window(Some(host.clone()));
    open_task(&mut ui);
    assert!(!enabled(&ui, REVIEW));
    assert_eq!(
        ui.node(REVIEW).unwrap().control.accessibility_label(),
        Some("Review agent work")
    );
    assert_eq!(
        ui.node("task-agent-save-first")
            .unwrap()
            .control
            .accessibility_label(),
        Some(SAVE_FIRST)
    );
    ui.input(REVIEW, Input::Activate);
    settle(&mut ui);
    assert!(host.prepared.lock().unwrap().is_empty());
}

#[test]
fn checking_finds_no_run_then_a_run_that_opens_in_workbench() {
    let empty = Arc::new(Fake::default());
    let mut ui = window(Some(empty.clone()));
    open_task(&mut ui);
    assert!(enabled(&ui, STATUS));
    assert!(ui.input(STATUS, Input::Activate));
    assert_eq!(name(&ui, STATUS), "Checking…");
    assert!(!enabled(&ui, STATUS));
    settle(&mut ui);
    assert_eq!(empty.checks.lock().unwrap().len(), 1);
    assert_eq!(name(&ui, STATUS), "Check latest agent run");
    assert_eq!(name(&ui, "task-agent-run"), NO_RUN);
    assert!(ui.node(RESULT).is_none());

    let host = Arc::new(Fake {
        run: Some((run_id(), "Running in /repo".into())),
        ..Fake::default()
    });
    let mut ui = window(Some(host.clone()));
    open_task(&mut ui);
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    assert_eq!(name(&ui, "task-agent-run"), "Running in /repo");
    assert!(enabled(&ui, RESULT));
    let note = ui.node("task-agent-note").unwrap().bounds.y;
    assert!(ui.node(RESULT).unwrap().bounds.y < note);
    assert!(ui.input(RESULT, Input::Activate));
    settle(&mut ui);
    if cfg!(target_os = "macos") {
        assert!(host.opened.lock().unwrap().is_empty());
        assert!(ui.node("workbench-page").is_some());
    } else {
        assert_eq!(*host.opened.lock().unwrap(), vec![run_id()]);
    }
}

#[test]
fn a_failed_check_explains_itself() {
    let host = Arc::new(Fake {
        fail: Some("Server offline.".into()),
        ..Fake::default()
    });
    let mut ui = window(Some(host));
    open_task(&mut ui);
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    assert_eq!(
        ui.node("task-agent-run")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Could not check agent work. Server offline.")
    );
}

#[test]
fn saved_tasks_prepare_a_handoff_and_open_it() {
    let host = Arc::new(Fake::default());
    let (_dir, mut ui) = saved_desktop(host.clone());
    open_task(&mut ui);
    assert!(ui.node("task-agent-save-first").is_some());
    settle(&mut ui);
    assert!(
        ui.node("task-agent-save-first").is_none(),
        "saved checkpoint"
    );
    assert!(enabled(&ui, REVIEW));
    assert!(ui.input(REVIEW, Input::Activate));
    assert!(!enabled(&ui, REVIEW));
    assert_eq!(name(&ui, "task-agent-preparing"), PREPARING);
    settle(&mut ui);
    let prepared = host.prepared.lock().unwrap().clone();
    assert_eq!(prepared.len(), 1);
    assert_eq!(prepared[0].item.title, "Review");
    assert_eq!(prepared[0].project_path, "");
    assert_eq!(prepared[0].permission_mode, PermissionMode::Default);
    assert!(!prepared[0].model.is_empty());
    if cfg!(target_os = "macos") {
        assert!(host.opened.lock().unwrap().is_empty());
        assert!(ui.node("workbench-page").is_some());
        assert!(ui.input("workbench-task", Input::Activate));
        settle(&mut ui);
    } else {
        assert_eq!(*host.opened.lock().unwrap(), vec![handoff_id()]);
    }
    assert!(ui.node("task-agent-preparing").is_none());
    assert!(enabled(&ui, REVIEW));
}

#[test]
fn an_edit_while_preparing_keeps_the_task_open() {
    let host = Arc::new(Fake::default());
    let (_dir, mut ui) = saved_desktop(host.clone());
    open_task(&mut ui);
    settle(&mut ui);
    assert!(ui.input(REVIEW, Input::Activate));
    let pending = ui.take_requests();
    assert!(ui.input("task-detail-title", Input::Edit("Changed".into())));
    for request in pending {
        if let Some(done) = request.run() {
            ui.complete(done);
        }
    }
    settle(&mut ui);
    assert_eq!(host.prepared.lock().unwrap().len(), 1);
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.node("workbench-page").is_none());
    assert!(ui.node("task-detail-title").is_some());
}

#[test]
fn a_failed_preparation_shows_its_error() {
    let host = Arc::new(Fake {
        fail: Some("Workbench refused the task.".into()),
        ..Fake::default()
    });
    let (_dir, mut ui) = saved_desktop(host.clone());
    open_task(&mut ui);
    settle(&mut ui);
    assert!(ui.input(REVIEW, Input::Activate));
    settle(&mut ui);
    assert_eq!(
        ui.node("task-agent-error")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Workbench refused the task.")
    );
    assert!(host.opened.lock().unwrap().is_empty());
}

#[test]
fn lines_break_where_the_desktop_panel_breaks_them() {
    assert_eq!(
        wrap_like_desktop(
            "Choose a project, model and access in Workbench before starting.",
            12,
            350
        ),
        [
            "Choose a project, model and access in",
            "Workbench before starting."
        ]
    );
    assert_eq!(
        wrap_like_desktop(SAVE_FIRST, 14, 350),
        ["Save task changes before preparing", "agent work."]
    );
    assert_eq!(wrap_like_desktop("", 12, 350), [""]);
    let long = "x".repeat(60);
    let lines = wrap_like_desktop(&long, 12, 350);
    assert_eq!(lines.concat(), long);
    assert!(lines.iter().all(|line| line.chars().count() <= 46));
}

#[test]
fn short_windows_keep_the_docked_panel_and_leave_out_the_handoff() {
    let mut ui = window(Some(Arc::new(Fake::default())));
    open_task(&mut ui);
    ui.resize(1280., 800.);
    assert!(ui.node("task-detail-title-label").is_some(), "docked panel");
    assert_eq!(ui.node(REVIEW).is_some(), panel::SCROLLS);
    ui.resize(1280., 900.);
    assert!(ui.node(REVIEW).is_some());
    assert_eq!(
        ui.node("task-planning").is_some(),
        !panel::SCROLLS,
        "planning folds away only where the panel cannot scroll"
    );
    ui.resize(1280., 1100.);
    assert!(ui.node("task-planning").is_none(), "planning shows inline");
}

#[test]
fn panels_that_cannot_scroll_drop_the_handoff_before_planning() {
    let section = 120.;
    let short = panel::fit(false, true, panel::DOCKED_HEIGHT + section - 1., section);
    assert!(short.docked && !short.handoff && !short.inline_planning);
    let tall = panel::fit(
        false,
        true,
        panel::INLINE_PLANNING_HEIGHT + section,
        section,
    );
    assert!(tall.docked && tall.handoff && tall.inline_planning);
    let between = panel::fit(false, true, panel::INLINE_PLANNING_HEIGHT, section);
    assert!(between.handoff && !between.inline_planning);
    let scrolling = panel::fit(true, true, 300., section);
    assert!(scrolling.docked && scrolling.handoff && scrolling.inline_planning);
    assert!(!panel::fit(true, false, 1100., section).docked);
}

#[test]
fn the_handoff_keeps_its_place_while_its_task_stays_selected() {
    let host = Arc::new(Fake {
        fail: Some("Server offline.".into()),
        ..Fake::default()
    });
    let mut ui = window(Some(host));
    open_task(&mut ui);
    let fit = |ui: &Session<Sidebar>| ui.model().dock.board.handoff_fit.map(|fit| fit.2);
    let measured = fit(&ui);
    assert!(measured.is_some_and(|section| section > 0.));
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    assert!(ui.node("task-agent-run").is_some());
    assert_eq!(fit(&ui), measured, "an error line keeps the measured room");
    ui.resize(1280., 1000.);
    assert!(
        fit(&ui) > measured,
        "a new height measures the longer section"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn apple_workbench_palette_uses_the_app_session_without_launching_the_browser() {
    let host = Arc::new(Fake::default());
    let mut ui = window(Some(host.clone()));
    assert!(ui.input("draft", Input::Edit("retain work".into())));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input(
        "command-query",
        Input::Edit("agents, delivery, verification".into())
    ));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing embedded Workbench destination"
    );
    let Control::WebView { url, session, .. } = &ui.node("workbench-page").unwrap().control else {
        panic!("expected WebKit")
    };
    assert!(url.starts_with("http://127.0.0.1:39117/api/workbench/ui"));
    assert!(session.options().profile.is_none());
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.input("workbench-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "retain work");
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_latest_run_opens_in_place_and_returns_to_the_same_edited_task() {
    let host = Arc::new(Fake {
        run: Some((run_id(), "Running in /repo".into())),
        ..Fake::default()
    });
    let mut ui = window(Some(host.clone()));
    open_task(&mut ui);
    assert!(ui.input("task-detail-title", Input::Edit("New title".into())));
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input(RESULT, Input::Activate));
    settle(&mut ui);
    assert!(
        host.opened.lock().unwrap().is_empty(),
        "Task run must open inside Workbench without launching an external browser"
    );
    let Control::WebView { url, session, .. } = &ui.node("workbench-page").unwrap().control else {
        panic!("expected embedded task run")
    };
    assert_eq!(url, "http://127.0.0.1:39117/api/workbench/ui#handoff=run-7");
    assert!(session.options().profile.is_none());
    assert_eq!(ui.take_focus(), Some("workbench-task"));
    assert!(ui.input("workbench-task", Input::Activate));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), Some(STATUS));
    assert_eq!(name(&ui, "task-agent-run"), "Running in /repo");
    assert_eq!(ui.model().dock.board.items[0].title, "New title");
    let checks = host.checks.lock().unwrap().clone();
    assert_eq!(checks, vec![ui.model().dock.board.items[0].id.clone(); 2]);
    assert!(host.prepared.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_is_reachable_on_a_compact_task_with_a_saved_edit() {
    let host = Arc::new(Fake::default());
    let (_dir, mut ui) = saved_desktop(host.clone());
    open_task(&mut ui);
    ui.resize(610., 570.);
    assert!(ui.input("task-detail-title", Input::Edit("Updated task".into())));
    settle(&mut ui);
    assert!(
        ui.node(REVIEW).is_some(),
        "Compact task detail must offer saved agent work for review"
    );
    assert!(ui.input(REVIEW, Input::Activate));
    assert!(!ui.input(REVIEW, Input::Activate));
    settle(&mut ui);
    let copies = host.prepared.lock().unwrap().clone();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].item.title, "Updated task");
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.node("workbench-page").is_some());
    assert!(ui.input("workbench-task", Input::Activate));
    settle(&mut ui);
    assert_eq!(name(&ui, "task-agent-run"), NO_RUN);
    assert_eq!(host.prepared.lock().unwrap().len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_requires_a_valid_local_owner_page_and_an_exact_saved_response() {
    for origin in [
        "http://127.0.0.1:39117/api/workbench/ui?test=1",
        "http://127.0.0.1:39117/api/workbench/ui#handoff=other",
        "https://example.invalid/api/workbench/ui",
        "unavailable",
    ] {
        let host = Arc::new(Fake {
            origin: Some(origin),
            ..Fake::default()
        });
        let (_dir, mut ui) = saved_desktop(host.clone());
        open_task(&mut ui);
        settle(&mut ui);
        assert!(ui.node(REVIEW).is_none());
        assert!(ui.node(STATUS).is_none());
        assert!(host.opened.lock().unwrap().is_empty());
        assert!(host.prepared.lock().unwrap().is_empty());
    }
    let mut model = Sidebar::fixture();
    model.dock.board.handoff.host = Some(Arc::new(Fake::default()));
    model.dock.library.source = Some("/fixture/read-only.json".into());
    let mut ui = Session::new(model, 1280., 900.);
    open_task(&mut ui);
    assert!(ui.node(REVIEW).is_none() && ui.node(STATUS).is_none());
    let host = Arc::new(Fake {
        mismatched: true,
        ..Fake::default()
    });
    let (_dir, mut ui) = saved_desktop(host.clone());
    open_task(&mut ui);
    settle(&mut ui);
    assert!(ui.input(REVIEW, Input::Activate));
    settle(&mut ui);
    assert!(ui.node("workbench-page").is_none());
    assert!(ui.node("task-agent-error").is_some());
    assert!(ui.node("task-detail-title").is_some());
    assert_eq!(host.prepared.lock().unwrap().len(), 1);
    assert!(host.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_ignores_stale_status_access_and_workbench_returns() {
    let host = Arc::new(Fake {
        run: Some((run_id(), "Running in /repo".into())),
        ..Fake::default()
    });
    let mut ui = window(Some(host.clone()));
    open_task(&mut ui);
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    let button_action = |ui: &Session<Sidebar>, key| {
        let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
            panic!("expected button")
        };
        action.clone()
    };
    let open = button_action(&ui, RESULT);
    let check = button_action(&ui, STATUS);
    ui.dispatch(open.clone());
    let back = button_action(&ui, "workbench-task");
    ui.dispatch(back.clone());
    settle(&mut ui);
    assert!(ui.input(RESULT, Input::Activate));
    ui.dispatch(back);
    assert!(ui.node("workbench-page").is_some());
    assert!(ui.input("workbench-task", Input::Activate));
    settle(&mut ui);
    assert!(ui.input("task-detail-close", Input::Activate));
    ui.dispatch(open);
    ui.dispatch(check);
    settle(&mut ui);
    assert!(ui.node("workbench-page").is_none());
    assert_eq!(host.checks.lock().unwrap().len(), 3);
    assert!(host.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_stays_reachable_with_close_and_delete_on_small_screens() {
    let host = Arc::new(Fake::default());
    let mut model = Sidebar::fixture();
    model.dock.board.handoff.host = Some(host);
    let mut ui = Session::with_scroll_areas(model, 1280., 1100.);
    open_task(&mut ui);
    for width in [320., 390., 599., 600., 610., 819., 820., 1270.] {
        ui.resize(width, 570.);
        for key in [REVIEW, STATUS, "task-detail-close", "task-delete"] {
            let control = ui.node(key).unwrap().bounds;
            assert!(
                control.x >= 0. && control.x + control.width <= width,
                "{key} at {width}"
            );
            assert!(
                control.width > 0. && control.height >= 26.,
                "{key} at {width} was {control:?}"
            );
        }
        let area = ui
            .scroll_areas()
            .iter()
            .find(|area| area.key == "task-detail-scroll")
            .unwrap();
        assert!(
            area.viewport.height > 150. && area.content_height > area.viewport.height,
            "task details at {width}"
        );
        assert_eq!(ui.node(REVIEW).unwrap().scroll, Some(area.key));
        assert_eq!(ui.node(STATUS).unwrap().scroll, Some(area.key));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn task_handoff_keeps_the_selected_title_visible_beside_the_compact_panel() {
    struct Cell(Rows);
    impl App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut model = Sidebar::fixture();
    model.dock.board.handoff.host = Some(Arc::new(Fake::default()));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    open_task(&mut ui);
    for width in [600., 610., 639.] {
        ui.resize(width, 570.);
        let list = ui.node("task-list").expect("visible task list");
        let Control::List { rows, .. } = &list.control else {
            panic!("expected a list")
        };
        let cell = Session::new(Cell(rows.clone()), list.bounds.width - 64., 34.);
        assert!(
            cell.node("title").unwrap().bounds.width >= 140.,
            "Task titles must have room beside the compact panel at {width}"
        );
        assert!(cell.node("due").is_none());
        assert!(ui.node("task-detail-heading").unwrap().bounds.y < 85.);
        assert!(ui.node("task-column-title").is_some());
        for key in ["task-search", "task-hide", "task-mode-board", "task-new"] {
            let node = ui.node(key).unwrap();
            assert!(node.bounds.width > 50., "{key} at {width}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn returning_from_a_task_run_restores_the_owner_page_revision_and_route() {
    let host = Arc::new(Fake {
        run: Some((run_id(), "Running in /repo".into())),
        ..Fake::default()
    });
    let mut ui = window(Some(host.clone()));
    let page = |ui: &Session<Sidebar>| {
        let Control::WebView { url, revision, .. } = &ui.node("workbench-page").unwrap().control
        else {
            panic!("Expected embedded Workbench")
        };
        (url.clone(), *revision)
    };
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(12)));
    assert!(ui.input("workbench-refresh", Input::Activate));
    let original = page(&ui);
    assert!(ui.input("workbench-chat", Input::Activate));
    open_task(&mut ui);
    assert!(ui.input(STATUS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input(RESULT, Input::Activate));
    settle(&mut ui);
    assert!(page(&ui).0.ends_with("#handoff=run-7"));
    assert!(ui.input("workbench-refresh", Input::Activate));
    assert!(ui.input("workbench-task", Input::Activate));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), Some(STATUS));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some(STATUS)));
    assert!(ui.input(
        "command-query",
        Input::Edit("agents, delivery, verification".into())
    ));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(
        page(&ui),
        original,
        "Reviewing a task run replaced the owner Workbench page"
    );
    assert!(ui.node("workbench-task").is_none());
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(host.prepared.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn compact_task_filters_leave_room_for_the_full_heading_beside_window_buttons() {
    let mut model = Sidebar::fixture();
    model.title_inset = 88;
    model.dock.board.handoff.host = Some(Arc::new(Fake::default()));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    open_task(&mut ui);
    for width in [
        610., 420., 320., 354., 390., 479., 480., 520., 599., 600., 639.,
    ] {
        ui.resize(width, 570.);
        let heading = ui.node("tasks-heading").unwrap();
        assert_eq!(heading.control.name(), "All tasks");
        assert!(
            heading.bounds.width >= 90.,
            "The compact Tasks heading clips beside window controls at {width}: {:?}",
            heading.bounds
        );
        for key in ["task-search", "task-project-menu", "task-hide", "task-new"] {
            let r = ui.node(key).unwrap().bounds;
            assert!(
                r.x >= 0. && r.width >= 28. && r.x + r.width <= width,
                "{width}: {key} {r:?}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn compact_task_search_preserves_its_hint_and_chat_action() {
    let mut model = Sidebar::fixture();
    model.title_inset = 88;
    model.dock.board.handoff.host = Some(Arc::new(Fake::default()));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    open_task(&mut ui);
    for width in [320., 328., 340., 354., 390., 420.] {
        ui.resize(width, 570.);
        let search = ui.node("task-search").unwrap();
        assert_eq!(search.control.name(), "Search tasks");
        assert!(
            search.bounds.width >= 136.,
            "The compact search hint is cut short at {width}"
        );
        let chat = ui.node("tasks-chat").unwrap();
        assert_eq!(chat.control.name(), "Chat");
        assert!(chat.bounds.width >= 28. && chat.bounds.x + chat.bounds.width <= width);
    }
    ui.resize(320., 570.);
    assert!(ui.input("task-search", Input::Edit("Review".into())));
    ui.resize(420., 570.);
    let Control::Field { value, .. } = &ui.node("task-search").unwrap().control else {
        panic!("expected a search field")
    };
    assert_eq!(value, "Review");
    ui.resize(320., 570.);
    assert!(ui.input("tasks-chat", Input::Activate));
    assert!(ui.node("draft").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_task_details_fill_the_pane_and_keep_search() {
    let mut ui = window(Some(Arc::new(Fake::default())));
    open_task(&mut ui);
    for width in [390., 480., 640., 700., 787.] {
        ui.resize(width, 700.);
        let pane = if width < 640. { 0. } else { 248. };
        let title = ui.node("task-detail-title").unwrap().bounds;
        let right = title.x + title.width;
        assert!(
            title.x - pane < 20. && width - right < 20.,
            "details float in the pane at {width}: {title:?}"
        );
        let delete = ui.node("task-delete").unwrap().bounds;
        assert!(700. - (delete.y + delete.height) < 16., "{delete:?}");
        let search = ui.node("task-search").expect("search stays").bounds;
        assert!(search.y + search.height <= title.y);
    }
}
