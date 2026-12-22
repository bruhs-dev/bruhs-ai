use super::*;

fn dated_task(mode: TaskViewMode, due: &str, app: &mut Sidebar, cx: &mut Context<Action>) {
    use bruhs_ui::calendar as cal;
    let day = cal::Date::parse("2026-12-21", "%Y-%m-%d").unwrap();
    let noon = cal::instant_from_wall_clock(cal::at_hour(day, 12), cal::local_offset_minutes_east);
    app.dock.agenda.test_now = Some(EpochMs::new(noon).unwrap());
    let item = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[0]);
    item.status = Status::Todo.as_str().into();
    item.due_date = Some(due.into());
    app.dock.board.set_mode(mode);
    app.open_task_record("one", cx).unwrap();
}

fn check_date_cell(ui: &Session<Visit>, key: Key, date: &str, expected: &str, color: u32) {
    struct Cell(Rows);
    impl App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let node = ui.node(key).expect("tasks");
    let Control::List { rows, .. } = &node.control else {
        panic!("task rows")
    };
    assert_eq!(rows.items()[0].detail.as_deref(), Some(date));
    let cell = Session::new(
        Cell(rows.clone()),
        node.bounds.width,
        f64::from(rows.cell_height_at(0).unwrap()),
    );
    let due = &cell.node("due").expect("visible date").control;
    assert_eq!(
        due.name(),
        expected,
        "Render relative task dates using the local day"
    );
    let Control::Label {
        style: Some(style), ..
    } = due
    else {
        panic!("styled date")
    };
    assert_eq!(style.text.foreground, Some(peel::Rgb::from_hex(color)));
}

#[test]
fn task_dates_board_shows_today_and_keeps_the_original_due_value() {
    let mut ui = visit(|app, cx| dated_task(TaskViewMode::Board, "2026-12-21", app, cx));
    let color = appearance::prose().palette.accent[3];
    check_date_cell(&ui, "board-todo", "2026-12-21", "today", color);
    assert_eq!(text(&ui, "task-detail-due"), "2026-12-21");
    ui.resize(420., 800.);
    check_date_cell(&ui, "board-todo", "2026-12-21", "today", color);
}

#[test]
fn task_dates_list_shows_tomorrow_and_keeps_the_original_due_value() {
    let mut ui = visit(|app, cx| dated_task(TaskViewMode::List, "2026-12-22", app, cx));
    let color = appearance::prose().palette.text[4];
    check_date_cell(&ui, "task-list", "2026-12-22", "tomorrow", color);
    assert_eq!(text(&ui, "task-detail-due"), "2026-12-22");
    assert!(ui.input("task-detail-close", Input::Activate));
    ui.resize(420., 800.);
    check_date_cell(&ui, "task-list", "2026-12-22", "tomorrow", color);
}

#[test]
fn task_dates_schedule_the_next_local_midnight() {
    let mut ui = visit(|app, cx| dated_task(TaskViewMode::Board, "2026-12-22", app, cx));
    assert!(
        ui.take_requests()
            .iter()
            .any(|r| r.key() == Some("task-midnight")),
        "Update idle task dates at the next local midnight"
    );
}

#[test]
fn task_dates_arm_on_first_due_edit_and_cancel_when_cleared() {
    let mut ui = visit(|app, cx| app.open_task_record("one", cx).unwrap());
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("task-midnight")));
    assert!(ui.input("task-detail-due", Input::Edit("2026-12-31".into())));
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("task-midnight"))
        .expect("First dated task should schedule a midnight refresh");
    assert!(ui.input("task-detail-due", Input::Edit(String::new())));
    assert!(pending.run().is_none());
}

#[test]
fn task_dates_deferred_cells_keep_the_window_palette() {
    let mut ui = visit(|app, cx| {
        app.appearance = appearance::Desktop::from_saved(
            &serde_json::json!({"scheme":"light","light_theme":"ocean"}),
        );
        dated_task(TaskViewMode::Board, "2026-12-21", app, cx);
    });
    let light = bruhs_ui::tokens::ThemeFamily::Ocean.palette(bruhs_ui::tokens::ThemeMode::Light);
    check_date_cell(&ui, "board-todo", "2026-12-21", "today", light.accent[3]);
    ui.resize(420., 800.);
    check_date_cell(&ui, "board-todo", "2026-12-21", "today", light.accent[3]);
    ui.resize(1280., 900.);
    assert!(ui.input("task-mode-list", Input::Activate));
    assert!(ui.input("task-search", Input::Edit("Task one".into())));
    check_date_cell(&ui, "task-list", "2026-12-21", "today", light.accent[3]);
}
