use super::*;
use peel::{Input, Session};

pub(crate) struct TestPanel;
impl Backend for TestPanel {
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("unexpected project read")
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected stop")
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected dismissal")
    }
}

#[test]
fn linked_source_ranges_count_unicode_scalars_and_preserve_empty_lines() {
    let body = "A🍊\r\n中\n\nend";
    assert_eq!(source_range(body, 2, 2), Some(4..5));
    assert_eq!(source_range(body, 2, 4), Some(4..10));
    assert_eq!(source_range(body, 3, 3), Some(6..7));
    assert_eq!(source_range(body, 4, u32::MAX), Some(7..10));
    assert_eq!(source_range(body, u32::MAX, u32::MAX), None);
    assert_eq!(source_range("", 1, 1), None);
}

fn window() -> Session<Sidebar> {
    let mut app = Sidebar::fixture();
    app.panel.service = Some(Arc::new(TestPanel));
    Session::new(app, 1280., 740.)
}

#[test]
fn panel_omits_unavailable_shell_and_focuses_first_enabled_tool() {
    let mut ui = window();
    assert!(ui.input("panel-toggle", Input::Activate));
    assert!(ui.node("panel-terminal").is_none());
    let focus = ui.take_focus();
    assert_eq!(focus, Some("panel-diff"));
    assert!(!ui.character('s', focus));
    assert!(ui.character('t', focus));
    assert!(ui.node("panel-loading").is_some());
}

#[test]
fn panel_resize_cancels_when_a_dialog_covers_the_handle() {
    use peel::DividerEvent::*;
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    for event in [Press(740), Move(640)] {
        assert!(ui.input("panel-resize", Input::Divider(event)));
    }
    assert_eq!(ui.node("panel-resize").unwrap().bounds.x, 636.);
    assert!(ui.input("panel-add", Input::Activate));
    assert!(!ui.input("panel-resize", Input::Divider(Release)));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.node("panel-resize").unwrap().bounds.x, 736.);
    assert_eq!(ui.take_focus(), Some("panel-add"));
}

#[test]
fn panel_add_menu_dismissal_preserves_tasks_and_keyboard_focus() {
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    ui.dispatch(Action::Panel(Event::Changed(Arc::new(Snapshot {
        version: 1,
        tasks: Vec::new(),
    }))));
    for width in [1280., 768., 640.] {
        ui.resize(width, 740.);
        let previous = ui.dialog_bounds();
        assert!(ui.input("panel-add", Input::Activate));
        let menu = ui.dialog_bounds().expect("Add tool opens a menu");
        assert!(menu.width <= 160. && menu.x + menu.width <= width);
        assert!(
            ui.node("panel-tasks").is_none(),
            "existing tab offered twice"
        );
        assert_eq!(ui.take_focus(), Some("panel-diff"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.dialog_bounds(), previous);
        assert!(ui.node("panel-no-tasks").is_some());
        assert_eq!(ui.take_focus(), Some("panel-add"));
    }
}

fn task_row(ui: &Session<Sidebar>, index: usize) -> u64 {
    ui.model()
        .panel
        .rows
        .items()
        .iter()
        .filter(|item| !item.is_header())
        .nth(index)
        .expect("task row")
        .id
}

#[test]
fn panel_keeps_task_row_and_log_identity_when_other_tasks_change() {
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    let update = |version, ids: &[&str]| {
        Action::Panel(Event::Changed(Arc::new(Snapshot {
            version,
            tasks: ids
                .iter()
                .map(|&id| Task {
                    id: id.into(),
                    label: "Job".into(),
                    status: "Running".into(),
                    running: true,
                    log: format!("{id} output"),
                })
                .collect(),
        })))
    };
    ui.dispatch(update(1, &["a", "b"]));
    let row = task_row(&ui, 1);
    assert!(ui.input("panel-task-list", Input::Open(row)));
    let log = ui.model().panel.log.as_ref().expect("open log").snapshot();
    ui.dispatch(update(2, &["b", "c"]));
    assert_eq!(task_row(&ui, 0), row);
    assert!(ui
        .model()
        .panel
        .log
        .as_ref()
        .expect("still open")
        .snapshot()
        .same_document(&log));
    ui.dispatch(update(3, &["c"]));
    assert!(ui.node("panel-log").is_none());
    assert!(!ui.input("panel-task-list", Input::Open(row)));
}

#[cfg(target_os = "macos")]
struct FixtureTerminal;
#[cfg(target_os = "macos")]
impl crate::terminal::Shell for FixtureTerminal {
    fn poll(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<crate::terminal::Status, String>> {
        std::task::Poll::Pending
    }
    fn input(&mut self, _: peel::DocumentKey) -> Result<(), String> {
        panic!("unexpected shell input")
    }
    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }
    fn screen(&self) -> peel::TextSnapshot {
        let mut screen = peel::TextBuffer::default();
        screen.push("ready 🍊\nsecond line");
        screen.snapshot()
    }
    fn title(&self) -> String {
        "Orchard".into()
    }
}

#[cfg(target_os = "macos")]
fn active_terminal() -> Session<Sidebar> {
    let mut app = Sidebar::fixture();
    app.panel.service = Some(Arc::new(TestPanel));
    let launched = std::cell::Cell::new(false);
    app.terminal.launch = Some(Box::new(move |location| {
        assert!(
            !launched.replace(true),
            "Moving a terminal started another shell"
        );
        assert!(location.script.is_none() && location.prefill.is_none());
        Box::new(FixtureTerminal)
    }));
    let mut ui = Session::new(app, 1280., 860.);
    assert!(ui.input("draft", Input::Edit("Keep this 🍊 ".into())));
    assert!(ui.input("terminal-toggle", Input::Activate));
    ui
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_drawer_moves_between_docks_without_relaunching_or_losing_resized_height() {
    use peel::DividerEvent::*;
    let mut ui = active_terminal();
    let height = |ui: &Session<Sidebar>| ui.node("terminal").unwrap().bounds.height;
    let initial = height(&ui);
    assert!(
        ui.node("terminal-resize").is_some(),
        "The terminal drawer has no resize handle"
    );
    for event in [Press(481), Move(391), Release] {
        assert!(ui.input("terminal-resize", Input::Divider(event)));
    }
    assert_eq!(height(&ui), initial + 90.);
    assert!(ui.input("terminal-move", Input::Activate));
    assert!(ui.node("terminal-resize").is_none());
    assert!(ui.node("panel-resize").is_some());
    assert!(height(&ui) > initial + 90.);
    assert_eq!(ui.take_focus(), Some("terminal"));
    assert!(ui.input("terminal-move", Input::Activate));
    assert_eq!(height(&ui), initial + 90.);
    assert!(ui.node("panel-resize").is_none());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep this 🍊 "
    );
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_cites_only_the_current_native_unicode_selection_without_sending() {
    let mut ui = active_terminal();
    assert!(
        ui.node("terminal-cite").is_some(),
        "Terminal selections cannot be cited in chat"
    );
    for (text, range) in [
        ("older 🍊\nsecond line", 6..10),
        ("ready 🍊\nsecond line", 6..7),
    ] {
        assert!(
            !ui.input_with_selection("terminal-cite", Input::Activate, |_| Some((
                text.into(),
                range
            )))
        );
    }
    assert!(
        ui.input_with_selection("terminal-cite", Input::Activate, |key| {
            assert_eq!(key, "terminal");
            Some(("ready 🍊\nsecond line".into(), 6..10))
        })
    );
    assert_eq!(ui.take_focus(), Some("draft"));
    let thread = &ui.model().threads[&ui.model().current];
    assert!(thread.draft.starts_with("Keep this 🍊 "));
    assert_eq!(thread.chips.len(), 1);
    assert!(
        matches!(&thread.chips[0].kind,bruhs_models::logic::context_chip::ChipKind::Terminal{label,excerpt} if label=="Terminal excerpt, Orchard" && excerpt=="🍊")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_move_keeps_the_empty_drawer_empty_until_an_explicit_launch() {
    let mut ui = active_terminal();
    assert!(ui.input("terminal-close", Input::Activate));
    assert!(ui.node("terminal-start").is_some());
    assert!(ui.input("terminal-move", Input::Activate));
    assert!(ui.node("terminal-start").is_some());
    assert!(ui.node("terminal").is_none());
    assert_eq!(ui.take_focus(), Some("terminal-new"));
    assert!(ui.input("terminal-move", Input::Activate));
    assert!(ui.node("terminal-start").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn terminal_minimum_side_panel_keeps_every_action_and_tab_visible() {
    let mut ui = active_terminal();
    assert!(ui.input("terminal-move", Input::Activate));
    ui.resize(768., 740.);
    for key in [
        "terminal-tab",
        "terminal-close",
        "terminal-cite",
        "terminal-new",
        "terminal-move",
        "terminal-hide",
    ] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(
            bounds.x >= 608. && bounds.width >= 24. && bounds.x + bounds.width <= 768.,
            "terminal header clipped {key} at the minimum width: {bounds:?}"
        );
    }
    let height = ui.node("terminal").unwrap().bounds.height;
    ui.resize(1280., 740.);
    assert_eq!(ui.node("terminal").unwrap().bounds.height, height + 32.);
}

#[test]
fn panel_task_commands_require_the_expanded_job_and_its_current_state() {
    #[derive(Default)]
    struct Commands(std::sync::Mutex<Vec<String>>);
    impl Backend for Commands {
        fn read(&self, _: &str, _: Read) -> Result<Page, String> {
            panic!("unexpected file read")
        }
        fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
            Box::pin(std::future::pending())
        }
        fn stop(&self, id: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("stop {id}"));
            Ok(())
        }
        fn dismiss(&self, id: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("dismiss {id}"));
            Ok(())
        }
    }
    let mut app = Sidebar::fixture();
    let commands = Arc::new(Commands::default());
    app.panel.service = Some(commands.clone());
    let mut ui = Session::new(app, 1280., 740.);
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    let update = |version, jobs: &[(&str, bool)]| {
        Action::Panel(Event::Changed(Arc::new(Snapshot {
            version,
            tasks: jobs
                .iter()
                .map(|&(id, running)| Task {
                    id: id.into(),
                    label: "Preview".into(),
                    status: if running { "Running" } else { "Stopped" }.into(),
                    running,
                    log: format!("{id} output 🍊"),
                })
                .collect(),
        })))
    };
    ui.dispatch(update(1, &[("a", true), ("b", true)]));
    let row = task_row(&ui, 1);
    assert!(ui.input("panel-task-list", Input::Open(row)));
    assert!(ui.node("panel-stop").is_some());
    ui.dispatch(Action::Panel(Event::Stop("a".into())));
    ui.dispatch(Action::Panel(Event::Dismiss("b".into())));
    assert!(
        commands.0.lock().unwrap().is_empty(),
        "Inactive task controls reached the background registry"
    );
    assert!(ui.input("panel-stop", Input::Activate));
    ui.dispatch(update(2, &[("b", false), ("a", true)]));
    assert!(ui.node("panel-stop").is_none());
    ui.dispatch(Action::Panel(Event::Stop("b".into())));
    assert!(ui.input("panel-dismiss", Input::Activate));
    ui.dispatch(update(3, &[("a", true)]));
    ui.dispatch(Action::Panel(Event::Dismiss("b".into())));
    assert!(ui.node("panel-log").is_none());
    assert!(!ui.input("panel-task-list", Input::Open(row)));
    assert_eq!(*commands.0.lock().unwrap(), ["stop b", "dismiss b"]);
    #[cfg(target_os = "macos")]
    {
        let current = task_row(&ui, 0);
        let stop = |key| Input::ContextMenu(key, "stop-background-task");
        let dismiss = |key| Input::ContextMenu(key, "dismiss-background-task");
        assert!(!ui.input("panel-task-list", dismiss(row)));
        assert!(!ui.input("panel-task-list", dismiss(current)));
        assert!(ui.input("panel-task-list", stop(current)));
        ui.dispatch(update(4, &[("a", false), ("other", true)]));
        assert!(!ui.input("panel-task-list", stop(current)));
        assert!(ui.input("panel-task-list", dismiss(current)));
        assert_eq!(
            *commands.0.lock().unwrap(),
            ["stop b", "dismiss b", "stop a", "dismiss a"]
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_task_sections_skip_headers_and_hide_empty_groups() {
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    let update = |version, tasks: &[(&str, bool)]| {
        Action::Panel(Event::Changed(Arc::new(Snapshot {
            version,
            tasks: tasks
                .iter()
                .map(|&(name, running)| Task {
                    id: name.into(),
                    label: name.into(),
                    running,
                    log: name.into(),
                    status: if running {
                        "Shell · Running"
                    } else {
                        "Shell · Done"
                    }
                    .into(),
                })
                .collect(),
        })))
    };
    ui.dispatch(update(1, &[("Build", false), ("Index", true)]));
    let items = ui.model().panel.rows.items();
    assert_eq!(
        items
            .iter()
            .map(|row| row.label.as_ref())
            .collect::<Vec<_>>(),
        ["Running", "Index", "Recent", "Build"],
        "Mac tasks lack Running and Recent sections"
    );
    let headers = [items[0].id, items[2].id];
    let build = items[3].id;
    for id in headers {
        assert!(!ui.input("panel-task-list", Input::Open(id)));
    }
    assert!(ui.input("panel-task-list", Input::Open(build)));
    assert!(ui.node("panel-dismiss").is_some());
    ui.dispatch(update(2, &[("Build", false)]));
    let items = ui.model().panel.rows.items();
    assert_eq!(items.len(), 2);
    assert_eq!([items[0].id, items[1].id], [headers[1], build]);
    assert!(ui.node("panel-log").is_some());
    ui.dispatch(update(3, &[]));
    assert!(ui.model().panel.rows.items().is_empty());
    assert!(ui.node("panel-log").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn panel_task_compact_rows_keep_the_title_and_command_visible() {
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    ui.dispatch(Action::Panel(Event::Changed(Arc::new(Snapshot {
        version: 1,
        tasks: vec![Task {
            id: "check".into(),
            label: "Verify the build".into(),
            status: "Shell · Running".into(),
            running: true,
            log: "Test only".into(),
        }],
    }))));
    let height = |ui: &Session<Sidebar>| {
        let peel::Control::List { rows, .. } = &ui.node("panel-task-list").unwrap().control else {
            panic!("task list")
        };
        rows.cell_height_at(1).unwrap_or_default()
    };
    let wide = height(&ui);
    let id = task_row(&ui, 0);
    ui.resize(768., 740.);
    assert!(
        height(&ui) > wide,
        "Narrow tasks must reflow the title above the status and command"
    );
    assert_eq!(task_row(&ui, 0), id);
    assert!(ui.input("panel-task-list", Input::Open(id)));
    assert!(ui.node("panel-stop").is_some());
    assert!(ui.node("panel-dismiss").is_none());
    ui.resize(1280., 740.);
    assert_eq!(height(&ui), wide);
    assert!(ui.node("panel-log").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn panel_task_rows_keep_kind_and_terminal_status_distinct() {
    let mut ui = window();
    ui.dispatch(Action::Panel(Event::Open(Tool::Tasks)));
    let tasks = ["Teamwork · Done", "Agent · Failed", "Subagent · Stopped"]
        .into_iter()
        .map(|status| Task {
            id: status.into(),
            label: "Inspect fruit".into(),
            status: status.into(),
            running: false,
            log: "Unrelated output".into(),
        })
        .collect();
    ui.dispatch(Action::Panel(Event::Changed(Arc::new(Snapshot {
        version: 1,
        tasks,
    }))));
    let rows = ui.model().panel.rows.items();
    assert_eq!(
        rows[1].leading.as_deref(),
        Some("Teamwork"),
        "Task kind must have its own badge"
    );
    for (row, status) in rows[1..].iter().zip(["Done", "Failed", "Stopped"]) {
        assert_eq!(row.detail.as_deref(), Some(status));
        let text = row.display_text(", ");
        assert!(text.contains(status) && text.contains("Inspect fruit"));
        assert!(!text.contains("Unrelated output"));
    }
}
