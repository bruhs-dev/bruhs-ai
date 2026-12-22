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

#[test]
fn short_task_details_edit_recurrence_inline_and_retain_dates_across_sheet_resize() {
    let mut app = Sidebar::fixture();
    app.dock.board.items = Arc::new(vec![task("one"), task("two")]);
    let mut ui = Session::with_scroll_areas(
        Visit(app, |app, cx| {
            let item = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[0]);
            item.planning.time_block_event_ids = vec!["slot".into()];
            dated_task(TaskViewMode::Board, "2026-12-21", app, cx);
        }),
        320.,
        400.,
    );
    assert!(
        ui.node("task-repeat").is_some(),
        "Short task details hide recurrence behind a separate planning sheet"
    );
    assert!(ui.node("task-planning").is_none());
    assert!(ui.input("task-repeat", Input::Activate));
    assert_eq!(ui.node("task-repeat").unwrap().control.name(), "Daily");
    assert!(ui.input("task-estimate", Input::Activate));
    assert!(ui.input("task-cycle", Input::Edit("2026 W52".into())));
    assert!(ui.input("task-waiting-on", Input::Edit("Review".into())));
    assert!(ui.input("task-dependencies", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-add-dependency"));
    assert!(ui.input("task-add-dependency", Input::Open(1)));
    assert_eq!(ui.take_focus(), Some("task-dependencies"));
    assert_eq!(
        ui.node("task-dependency-0").unwrap().control.name(),
        "Review"
    );
    assert_eq!(
        ui.node("task-focus-blocks").unwrap().control.name(),
        "Scheduled in 1 focus block(s)"
    );
    ui.resize(390., 740.);
    assert!(ui.input("task-planning", Input::Activate));
    assert_eq!(
        ui.node("task-estimate").unwrap().control.name(),
        "15 minutes"
    );
    assert_eq!(text(&ui, "task-cycle"), "2026 W52");
    assert_eq!(text(&ui, "task-waiting-on"), "Review");
    ui.resize(390., 400.);
    assert!(ui.input("task-repeat", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-estimate"));
    assert_eq!(ui.node("task-repeat").unwrap().control.name(), "Weekdays");
    assert_eq!(text(&ui, "task-detail-due"), "2026-12-21");
    assert!(ui.input("task-dependencies", Input::Activate));
    ui.resize(390., 740.);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-planning"));
    let items = &ui.model().0.dock.board.items;
    assert_eq!(items[0].planning.dependency_ids, ["two"]);
    assert_eq!(items[0].planning.time_block_event_ids, ["slot"]);
    assert!(items[1].planning.recurrence.is_none());
    assert!(items[1].planning.dependency_ids.is_empty());
}

#[test]
fn scheduled_task_keeps_the_dependency_label_and_its_controls_in_view_at_scroll_end() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let source = root.path().join("source");
    let copy = root.path().join("copy");
    let initial = serde_json::json!({
        "threads":[{"id":"a","title":"Hello","project_name":"","messages":[]}],
        "work_items":[
            {"id":"work","title":"Review","status":"todo","priority":"high","updated_at":1,
             "planning":{"dependency_ids":["source"],"time_block_event_ids":["a","b"]}},
            {"id":"source","title":"Review style","status":"done","priority":"low","updated_at":2}
        ]
    });
    std::fs::write(&source, initial.to_string()).unwrap();
    let mut ui = Session::with_scroll_areas(
        crate::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-list", Input::Open(0)));
    for (width, height) in [(320., 400.), (390., 400.), (640., 480.)] {
        ui.resize(width, height);
        let area = ui
            .scroll_areas()
            .iter()
            .find(|area| area.key == "task-detail-scroll")
            .unwrap();
        let field = |key| ui.node(key).unwrap().bounds;
        let heading = field("task-dependencies-label");
        let picker = field("task-dependencies");
        let chip = field("task-dependency-0");
        let blocks = field("task-focus-blocks");
        let top = area.content_height - area.viewport.height;
        assert!(heading.y>=top, "Bottom of short task panel clips the Dependencies heading at {width}: {}pt above the viewport", top-heading.y);
        assert!(heading.y + heading.height <= picker.y);
        let gap = chip.y - picker.y - picker.height;
        assert!(
            (8.0..=10.).contains(&gap),
            "Dependencies must sit beside their picker, gap {gap}"
        );
        assert!(chip.y + chip.height < blocks.y);
        assert!(blocks.y + blocks.height <= area.content_height);
        assert_eq!(field("task-body").height, 118.);
        assert!(ui.input("task-dependencies", Input::Down));
        assert_eq!(ui.take_focus(), Some("task-dependency-0"));
    }
    assert!(ui.input("task-dependency-0", Input::Activate));
    assert!(ui.node("task-dependency-0").is_none());
    assert_eq!(ui.take_focus(), Some("task-dependencies"));
    let picker = ui.node("task-dependencies").unwrap().bounds;
    let blocks = ui.node("task-focus-blocks").unwrap().bounds;
    assert!(blocks.y > picker.y + picker.height);
    assert_eq!(
        ui.node("task-focus-blocks").unwrap().control.name(),
        "Scheduled in 2 focus block(s)"
    );
}
