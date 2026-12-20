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
    let row = ui.model().panel.rows.items()[1].id;
    assert!(ui.input("panel-task-list", Input::Open(row)));
    let log = ui.model().panel.log.as_ref().expect("open log").snapshot();
    ui.dispatch(update(2, &["b", "c"]));
    assert_eq!(ui.model().panel.rows.items()[0].id, row);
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
