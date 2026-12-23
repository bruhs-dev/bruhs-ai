use super::*;

#[test]
fn dates_cross_calendar_boundaries_and_ignore_invalid_input() {
    let today = Date::new(2028, 2, 28).unwrap();
    let future = Rgb::from_hex(appearance::prose().palette.text[4]);
    assert_eq!(
        display("2028-02-29", today),
        Some(("tomorrow".into(), future))
    );
    assert_eq!(display("2028-03-01", today), Some(("Mar 1".into(), future)));
    assert_eq!(
        display("2027-12-31", today),
        Some(("Dec 31".into(), appearance::danger_menu()))
    );
    assert_eq!(
        display("2028-01-01", Date::new(2027, 12, 31).unwrap()),
        Some(("tomorrow".into(), future))
    );
    assert_eq!(display("2027-02-29", today), None);
    assert_eq!(display("", today), None);
}

#[test]
fn midnight_uses_the_new_utc_offset_after_a_clock_change() {
    for (month, day, offset, hours) in [(3, 8, -360, 23), (11, 1, -300, 25)] {
        let day = Date::new(2026, month, day).unwrap();
        let start = cal::instant_from_wall_clock(cal::at_hour(day, 0), |_| offset);
        let zone = |ms| {
            if ms < start + 7_200_000 {
                offset
            } else {
                -660 - offset
            }
        };
        assert_eq!(
            until_tomorrow(start, day, zone),
            Some(Duration::from_secs(3600 * hours))
        );
        assert_eq!(
            until_tomorrow(
                start + i64::try_from(3600 * hours).unwrap() * 1000 - 1,
                day,
                zone
            ),
            Some(Duration::from_millis(1))
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn delivering_midnight_updates_overdue_without_moving_an_active_editor() {
    use peel::{App, Control, Input, Session};
    struct Clock(Sidebar, EpochMs);
    impl App for Clock {
        type Action = Action;
        fn start(&mut self, cx: &mut Context<Action>) {
            self.0.open_task_record("one", cx).unwrap();
        }
        fn view(&self) -> View<Action> {
            self.0.view()
        }
        fn prepare_view(&mut self, bounds: Rect) {
            self.0.prepare_view(bounds);
        }
        fn view_for(&self, bounds: Rect) -> View<Action> {
            self.0.view_for(bounds)
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            if matches!(action, Action::Dock(Event::Task(Edit::Midnight))) {
                self.0.dock.agenda.test_now = Some(self.1);
            }
            self.0.update(action, cx);
        }
    }
    let start = Date::new(2026, 12, 21).unwrap();
    let midnight = cal::instant_from_wall_clock(
        cal::at_hour(start.succ().unwrap(), 0),
        cal::local_offset_minutes_east,
    );
    let mut app = Sidebar::fixture();
    app.dock.agenda.test_now = Some(EpochMs::new(midnight - 1000).unwrap());
    let item = Task {
        id: "one".into(),
        title: "Draft".into(),
        description: None,
        project_id: None,
        status: Status::Todo.as_str().into(),
        priority: Priority::None.as_str().into(),
        due_date: Some(start.to_string()),
        planning: Default::default(),
        source: None,
        updated_at: EpochMs::new(midnight - 2000).unwrap(),
    };
    app.dock.board.items = Arc::new(vec![Arc::new(item)]);
    app.dock.board.set_mode(TaskViewMode::List);
    let mut ui = Session::new(Clock(app, EpochMs::new(midnight).unwrap()), 1280., 900.);
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("task-midnight"))
        .unwrap();
    assert_eq!(pending.delay(), Some(Duration::from_secs(1)));
    assert_eq!(ui.model().0.dock.board.counts.overdue, 0);
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert!(ui.input("task-detail-title", Input::Edit("In progress".into())));
    let old = ui.model().0.dock.board.items.clone();
    let selected = ui.model().0.dock.board.selected;
    assert!(ui.complete(pending.run().unwrap()));
    assert_eq!(ui.take_focus(), None);
    let board = &ui.model().0.dock.board;
    assert_eq!(board.selected, selected);
    assert_eq!(board.counts.overdue, 1);
    assert!(Arc::ptr_eq(&old, &board.items));
    assert!(
        matches!(&ui.node("task-detail-title").unwrap().control, Control::Field{value,..} if value.as_str()=="In progress")
    );
    let next = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("task-midnight"))
        .unwrap();
    ui.dispatch(action(Event::Chat));
    assert!(ui.complete(next.run().unwrap()));
    assert!(ui.model().0.dock.page == Page::Chat);
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("task-midnight")));
}
