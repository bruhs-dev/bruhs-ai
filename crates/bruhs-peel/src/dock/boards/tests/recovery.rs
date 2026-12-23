use super::*;

fn action(ui: &Session<Sidebar>, key: Key) -> Action {
    let peel::Control::Button { action, .. } = &ui.node(key).unwrap().control else {
        panic!("Missing recovery button")
    };
    action.clone()
}

#[test]
fn retry_is_bound_to_the_edit_and_failure_shown_when_pressed() {
    let (mut ui, store) = failed();
    let retry = action(&ui, "board-retry-save");
    let copy = action(&ui, "board-save-copy");
    draw(&mut ui, 192.);
    ui.dispatch(retry);
    ui.dispatch(copy);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.delay().is_some()));
    let latest = document(&ui).clone();
    assert_eq!(latest.revision, 2);
    let old_retry = action(&ui, "board-retry-save");
    let old_copy = action(&ui, "board-save-copy");
    press(&mut ui, "board-retry-save");
    assert!(ui.node("board-save-copy").is_none());
    ui.dispatch(old_copy.clone());
    finish(&mut ui);
    ui.dispatch(old_copy);
    ui.dispatch(old_retry);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.delay().is_some()));
    let hidden = action(&ui, "board-save-copy");
    press(&mut ui, "board-file");
    ui.dispatch(hidden);
    assert!(ui.node("board-command-search").is_some());
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.delay().is_some()));
    press(&mut ui, "board-file");
    store.0.lock().unwrap().refuse_save = false;
    press(&mut ui, "board-retry-save");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert!(ui.node("board-retry-save").is_none());
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Saved");
    let db = store.0.lock().unwrap();
    assert_eq!(db.attempts, [1, 2, 2]);
    assert_eq!(db.boards.len(), 1);
    assert_eq!(db.boards[&latest.id].board, latest);
}

#[test]
fn narrow_recovery_survives_copy_failure_and_cannot_create_two_copies() {
    let (mut ui, store) = failed();
    let dirty = document(&ui).clone();
    for width in [1280., 610., 640., 392., 320.] {
        ui.resize(width, 570.);
        let canvas = ui.node(SURFACE).unwrap().bounds;
        let retry = ui.node("board-retry-save").unwrap().bounds;
        let copy = ui.node("board-save-copy").unwrap().bounds;
        assert!(retry.width >= 90. && copy.width >= 100.);
        assert!(retry.x + retry.width <= copy.x && copy.x + copy.width <= width);
        assert!(retry.y + retry.height <= canvas.y || retry.y >= canvas.y + canvas.height);
        assert!(canvas.height >= 144.);
    }
    store.0.lock().unwrap().refuse_copy = true;
    press(&mut ui, "board-save-copy");
    finish(&mut ui);
    assert_eq!(document(&ui), &dirty);
    assert_eq!(
        ui.node("board-notice").unwrap().control.name(),
        "Synthetic copy failure"
    );
    assert!(!ui.input("board-back", Input::Activate));
    store.0.lock().unwrap().refuse_copy = false;
    let duplicate = action(&ui, "board-save-copy");
    press(&mut ui, "board-save-copy");
    ui.dispatch(duplicate.clone());
    finish(&mut ui);
    ui.dispatch(duplicate);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.delay().is_some()));
    assert!(ui.node("board-save-copy").is_none());
    assert_eq!(document(&ui).shapes, dirty.shapes);
    assert!(!document(&ui).agent_read);
    let db = store.0.lock().unwrap();
    assert_eq!(db.attempts, [1]);
    assert_eq!(db.boards.len(), 2);
    assert!(db.boards[&dirty.id].board.agent_read);
    drop(db);
}

#[test]
fn short_windows_keep_the_canvas_and_command_recovery_route() {
    let (mut ui, store) = failed();
    ui.resize(320., 230.);
    assert!(ui.node(SURFACE).unwrap().bounds.height >= 100.);
    assert!(ui.node("board-save-copy").is_none());
    assert!(ui
        .node("board-notice")
        .unwrap()
        .control
        .name()
        .contains("Commands"));
    command(&mut ui, Op::SaveCopy);
    finish(&mut ui);
    assert!(ui.model().dock.boards.can_replace());
    assert_eq!(store.0.lock().unwrap().boards.len(), 2);
}
