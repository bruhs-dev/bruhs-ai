#![cfg(target_os = "macos")]

use peel::{App, Control, Input, Session};
use serde_json::json;

fn compact_board() -> (bruhs_os::temp::TempDir, Session<impl App>) {
    let dir = bruhs_os::temp::tempdir().expect("temporary workspace");
    let file = dir.path().join("source");
    std::fs::write(
        &file,
        json!({
            "threads":[{"id":"one","title":"Test","project_name":"","messages":[]}],
            "work_items":[
                {"id":"one","title":"Review","priority":"low","status":"todo","updated_at":1},
                {"id":"two","title":"Finished","priority":"low","status":"done","updated_at":2}
            ],
            "task_view_mode":"board"
        })
        .to_string(),
    )
    .expect("save task fixture");
    let app =
        bruhs_peel::open_workspace_copy(&file, &dir.path().join("copy")).expect("load task copy");
    let mut ui = Session::with_scroll_areas(app, 420., 800.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    (dir, ui)
}

fn count(ui: &Session<impl App>, key: &str) -> usize {
    let Control::List { rows, .. } = &ui.node(key).expect("column").control else {
        panic!("task column")
    };
    rows.items().len()
}

#[test]
fn task_compact_board_preserves_column_order_width_and_vertical_space() {
    let (_dir, mut ui) = compact_board();
    let first = ui.node("board-todo").unwrap().bounds;
    let last = ui.node("board-done").unwrap().bounds;
    assert_eq!(
        first.y, last.y,
        "Narrow task columns should share one horizontal row"
    );
    assert_eq!(first.width + 16., 190.);
    assert!(first.height > 500.);
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| a.key == "task-columns")
        .unwrap();
    assert_eq!(area.label, "Task board columns");
    ui.set_scroll_offset("task-columns", f64::MAX);
    let full = ui.scroll_offset("task-columns").unwrap();
    assert!(full > 400.);
    assert!(ui.input("task-hide", Input::Activate));
    assert!(ui.node("board-done").is_none());
    assert_eq!(ui.scroll_offset("task-columns"), Some(full - 202.));
    ui.resize(1280., 900.);
    assert!(ui.scroll_areas().iter().all(|a| a.key != "task-columns"));
    assert!(ui.node("board-progress").is_some());
}

#[test]
fn task_compact_board_drag_uses_visible_scrolled_column_bounds() {
    use peel::RowPointer::{Cancel, Move, Press, Release};
    let (_dir, mut ui) = compact_board();
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| a.key == "task-columns")
        .expect("Drag targets need a scrollable task board")
        .viewport;
    ui.set_scroll_offset("task-columns", 202.);
    let (x, y) = (area.x + 50., area.y + 64.);
    let (to_x, to_y) = (area.x + 240., area.y + 16.);
    assert!(!ui.row_pointer(Press("board-todo", 0, x + 202., y)));
    assert!(ui.row_pointer(Press("board-todo", 0, x, y)));
    assert!(ui.row_pointer(Move(to_x, to_y)));
    assert_eq!(ui.row_drop_target().unwrap().0, "board-progress");
    assert!(ui.row_pointer(Move(area.x + area.width + 1., to_y)));
    assert!(ui.row_drop_target().is_none());
    assert!(ui.row_pointer(Cancel));
    assert_eq!(count(&ui, "board-todo"), 1);
    assert!(ui.row_pointer(Press("board-todo", 0, x, y)));
    assert!(ui.row_pointer(Move(to_x, to_y)));
    assert!(ui.row_pointer(Release(to_x, to_y)));
    assert_eq!(count(&ui, "board-progress"), 1);
    assert_eq!(count(&ui, "board-todo"), 0);
    assert!(ui.node("task-body").is_none());
}

#[test]
fn task_delete_dialog_lines_its_controls_up_with_the_desktop() {
    let (_dir, mut ui) = compact_board();
    ui.resize(800., 700.);
    assert!(ui.input("board-todo", Input::Open(0)));
    assert!(ui.input("task-delete", Input::Activate));
    let bounds = |key: &str| ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds;
    let (cancel, confirm) = (bounds("remove-cancel"), bounds("remove-confirm"));
    assert_eq!((cancel.width, cancel.height), (65., 28.));
    assert_eq!((confirm.width, confirm.height), (65., 28.));
    assert_eq!(confirm.x - (cancel.x + cancel.width), 8.);
    let close = bounds("remove-close");
    assert_eq!((close.width, close.height), (30., 30.));
    assert_eq!(close.x + close.width, confirm.x + confirm.width);
}
