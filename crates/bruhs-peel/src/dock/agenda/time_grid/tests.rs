use super::*;
use peel::{Input, Session};

#[test]
fn agenda_narrow_day_lists_events_then_tasks_and_restores_the_grid() {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = date;
    a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 10))).unwrap());
    for (name, hour) in [("Review", 10), ("Brief", 10), ("Offsite", 0)] {
        let mut f = EventForm::at(cal::at_hour(date, hour));
        f.event.title = name.into();
        f.event.all_day = hour == 0;
        Arc::make_mut(&mut a.events).push(f.prepare().unwrap().0);
    }
    let task: Task = serde_json::from_value(serde_json::json!({
        "id":"due","title":"Follow up","status":"todo","priority":"medium",
        "due_date":"2026-05-12","updated_at":0
    }))
    .unwrap();
    model.dock.board.items = Arc::new(vec![Arc::new(task)]);
    let mut ui = Session::new(model, 640., 480.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(
        ui.node("calendar-day-header-0").is_none(),
        "narrow Day should show the agenda instead of the hourly grid"
    );
    assert_eq!(
        ui.node("calendar-day-date").unwrap().control.name(),
        "Tuesday, May 12"
    );
    assert!(ui.node("agenda-list").unwrap().bounds.height > 100.);
    let rows = ui.model().dock.agenda.rows.items();
    let names: Vec<_> = rows.iter().map(|item| item.label.as_ref()).collect();
    assert_eq!(names, ["Offsite", "Brief", "Review", "Follow up"]);
    assert!(ui.input("agenda-list", Input::Open(rows[1].id)));
    let Some(Form::Event(form)) = &ui.model().dock.agenda.form else {
        panic!("event editor")
    };
    assert_eq!(form.event.title, "Brief");
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.input("calendar-next", Input::Activate));
    assert_eq!(
        ui.node("agenda-empty").unwrap().control.name(),
        "No events or tasks for this day."
    );
    assert!(ui.input("calendar-prev", Input::Activate));
    ui.resize(768., 640.);
    assert!(ui.node("calendar-day-header-0").is_some());
    assert!(ui.node("calendar-day-date").is_none());
    let wide = ui.model().dock.agenda.rows.items();
    assert_eq!(&*wide[0].label, "Offsite");
    assert_eq!(&*wide[1].label, "Follow up");
    let old_key = wide[1].id;
    ui.resize(767., 640.);
    assert!(!ui.input("agenda-list", Input::Open(old_key)));
    assert_eq!(&*ui.model().dock.agenda.rows.items()[1].label, "Brief");
    assert!(ui.node("calendar-day-header-0").is_none());
    assert!(ui.input("calendar-week", Input::Activate));
    assert!(ui.node("calendar-day-header-6").is_some());
}

#[test]
fn agenda_scrollbar_drag_reaches_midnight_without_drafting_an_event() {
    use peel::ViewportPointer::*;
    let mut ui = empty_day();
    let header = ui.node("calendar-day-header-0").unwrap().bounds;
    let last = ui.node("slot-0-23").unwrap().bounds;
    let x = header.x + header.width - 8.;
    let start = last.y + last.height - 7.;
    let top = header.y + header.height + 9.;
    assert!(ui.node("slot-0-0").is_none());
    assert!(ui.viewport_pointer(Press(x, start)));
    assert!(ui.viewport_pointer(Move(x, top)));
    assert!(
        ui.node("slot-0-0").is_some(),
        "scrollbar drag did not reveal midnight"
    );
    assert!(ui.viewport_pointer(Release(x, top)));
    assert!(!ui.model().dock.agenda.editing());
    assert!(ui.viewport_pointer(Press(x, top)));
    assert!(ui.viewport_pointer(Move(x, start)));
    assert!(ui.viewport_pointer(Release(x, start)));
    assert_eq!(ui.node("slot-0-23").unwrap().bounds, last);
    assert!(!ui.model().dock.agenda.editing());
}

fn empty_day() -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    model.dock.agenda.anchor = date;
    model.dock.agenda.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 22))).unwrap());
    let mut ui = Session::new(model, 1280., 800.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    ui
}

fn review_week(start_minute: i64, minutes: i64, provider: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 4).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = date;
    a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 10))).unwrap());
    let start = cal::at_hour(date, 0) + Span::minutes(start_minute);
    let mut form = EventForm::at(start);
    form.event.title = "Review".into();
    form.end = cal::format_event_form_datetime(start + Span::minutes(minutes));
    let record = form.prepare().unwrap().0;
    if provider {
        a.provider = vec![record];
    } else {
        a.events = Arc::new(vec![record]);
    }
    let mut ui = Session::new(model, 1280., 1000.);
    ui.input("apps", Input::Activate);
    ui.input("apps-list", Input::Open(2));
    ui.input("calendar-week", Input::Activate);
    ui
}

#[test]
fn agenda_block_move_matches_gpui_snap_and_duration() {
    use peel::ViewportPointer::*;
    for minutes in [90, 10] {
        let mut ui = review_week(9 * 60, minutes, false);
        let original = ui.model().dock.agenda.events[0].clone();
        let b = ui.node("block-0-0").unwrap().bounds;
        let t = ui.node("slot-2-13").expect("Tuesday at one").bounds;
        let x = t.x + t.width / 2.;
        let y = t.y + 0.18 * HOUR + 8.;
        let press = Press(b.x + 8., b.y + 8.);
        assert!(ui.viewport_pointer(press), "local event must start a drag");
        assert!(ui.viewport_pointer(Move(x, y)));
        assert_eq!(ui.backgrounds().last().unwrap().bounds.y, t.y + HOUR / 4.);
        assert!(ui.viewport_pointer(Cancel));
        assert_eq!(times(&ui.model().dock.agenda.events[0]), times(&original));
        assert!(ui.viewport_pointer(press));
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        let start = cal::at_hour(Date::new(2026, 5, 5).unwrap(), 13) + Span::minutes(15);
        let saved = &ui.model().dock.agenda.events[0];
        assert_eq!(times(saved), Some((start, start + Span::minutes(minutes))));
        assert_eq!(saved.id, original.id);
        assert_eq!(saved.title, original.title);
    }
}

#[test]
fn agenda_block_resize_matches_gpui_minimum_and_click_still_opens() {
    use peel::ViewportPointer::*;
    let mut ui = review_week(9 * 60, 60, false);
    let b = ui.node("block-0-0").unwrap().bounds;
    let x = b.x + 10.;
    let y = b.y + 0.05 * HOUR;
    assert!(
        ui.viewport_pointer(Press(x, b.y + b.height - 3.)),
        "missing resize edge"
    );
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    let start = cal::at_hour(Date::new(2026, 5, 4).unwrap(), 9);
    assert_eq!(
        times(&ui.model().dock.agenda.events[0]),
        Some((start, start + Span::minutes(15)))
    );
    assert!(ui.viewport_pointer(Press(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    assert!(
        matches!(&ui.model().dock.agenda.form, Some(Form::Event(f)) if f.event.title == "Review")
    );
}

#[test]
fn agenda_block_provider_is_read_only_including_the_lower_edge() {
    let mut ui = review_week(9 * 60, 60, true);
    let b = ui.node("block-0-0").unwrap().bounds;
    for y in [b.y + 8., b.y + b.height - 3.] {
        assert!(!ui.viewport_pointer(peel::ViewportPointer::Press(b.x + 8., y)));
    }
    assert!(ui.input("block-0-0", Input::Activate));
    assert!(matches!(&ui.model().dock.agenda.form, Some(Form::Event(f)) if f.read_only));
}

#[test]
fn agenda_block_move_clamps_overnight_duration_to_midnight() {
    use peel::ViewportPointer::*;
    let mut ui = review_week(22 * 60 + 30, 150, false);
    ui.resize(1280., 1600.);
    let b = ui.node("block-0-0").unwrap().bounds;
    let t = ui.node("slot-3-23").expect("Wednesday at eleven").bounds;
    let x = t.x + 8.;
    let y = t.y + 0.75 * HOUR;
    assert!(ui.viewport_pointer(Press(b.x + 8., b.y)));
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    let end = cal::at_hour(Date::new(2026, 5, 7).unwrap(), 0);
    assert_eq!(
        times(&ui.model().dock.agenda.events[0]),
        Some((end - Span::minutes(150), end))
    );
}

fn week_with_task(hour: u32) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    model.dock.agenda.anchor = date;
    model.dock.agenda.test_now = Some(EpochMs::new(instant(cal::at_hour(date, hour))).unwrap());
    let task: Task = serde_json::from_value(serde_json::json!({
        "id":"task-1","title":"Write the brief","status":"todo","priority":"medium",
        "planning":{"estimate_minutes":45},"updated_at":0
    }))
    .unwrap();
    model.dock.board.items = Arc::new(vec![Arc::new(task)]);
    let mut ui = Session::new(model, 1280., 800.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-week", Input::Activate));
    ui
}

#[test]
fn agenda_task_drop_stays_visible_when_the_list_appears() {
    use peel::ViewportPointer::*;
    let mut ui = week_with_task(22);
    let task = ui.node("calendar-task-0").unwrap().bounds;
    let first = SLOTS[4]
        .iter()
        .filter_map(|key| ui.node(key))
        .find(|n| n.bounds.height >= HOUR - 2.)
        .unwrap()
        .bounds;
    let (x, y) = (first.x + 8., first.y + 3.);
    assert!(ui.viewport_pointer(Press(task.x + 8., task.y + 8.)));
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    assert_eq!(
        ui.node("block-0-0")
            .expect("dropped block remains visible")
            .bounds
            .y,
        first.y
    );
}

#[test]
fn agenda_rail_task_drag_creates_the_estimated_focus_block() {
    use peel::ViewportPointer::*;
    let date = Date::new(2026, 5, 12).unwrap();
    let mut ui = week_with_task(10);
    let task = ui.node("calendar-task-0").unwrap();
    assert_eq!(task.control.name(), "Write the brief");
    let row = task.bounds;
    let ten = ui.node("slot-4-10").expect("Thursday at ten").bounds;
    let x = ten.x + ten.width / 2.;
    let y = ten.y + 2.;
    let start_y = row.y + row.height / 2.;
    assert!(
        ui.viewport_pointer(Press(row.x + 24., start_y)),
        "rail task did not begin a drag"
    );
    let original = ui.backgrounds().to_vec();
    assert!(ui.viewport_pointer(Move(x, y)));
    let preview = ui.backgrounds().last().unwrap().bounds;
    assert_eq!(preview.height, 0.75 * HOUR);
    assert_eq!(preview.y, ten.y);
    assert!(preview.contains(x, y));
    assert!(ui.viewport_pointer(Move(row.x, row.y)));
    assert_eq!(ui.backgrounds(), original);
    assert!(ui.viewport_pointer(Release(row.x, row.y)));
    assert!(ui.model().dock.agenda.events.is_empty());
    assert!(ui.viewport_pointer(Press(row.x + 24., start_y)));
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Cancel));
    assert_eq!(ui.backgrounds(), original);
    assert!(!ui.viewport_pointer(Release(x, y)));
    assert!(ui.viewport_pointer(Press(row.x + 24., start_y)));
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    let dock = &ui.model().dock;
    let [block] = dock.agenda.events.as_slice() else {
        panic!("expected exactly one focus block")
    };
    let start = cal::at_hour(date + Span::days(2), 10);
    assert_eq!(block.title, "Focus: Write the brief");
    assert_eq!(times(block), Some((start, start + Span::minutes(45))));
    assert!(dock.board.items[0].planning.has_time_block(&block.id));
    assert!(ui.node("calendar-task-0").is_none());
}

#[test]
fn agenda_drag_down_wednesday_draws_the_same_range_as_gpui() {
    use peel::ViewportPointer::*;
    let mut ui = empty_day();
    ui.input("calendar-week", Input::Activate);
    let date = Date::new(2026, 5, 13).unwrap();
    let nine = ui.node("slot-3-9").unwrap().bounds;
    let eleven = ui.node("slot-3-11").unwrap().bounds;
    let x = nine.x + nine.width / 2.;
    let y = eleven.y + HOUR / 2.;
    let before = ui.backgrounds().to_vec();
    let version = ui.revision();
    for cancel in [true, false] {
        assert!(
            ui.viewport_pointer(Press(x, nine.y + 4.)),
            "no range gesture on Wednesday at 9"
        );
        assert!(ui.viewport_pointer(Move(x, y)));
        assert_eq!(ui.revision(), version);
        let preview = ui.backgrounds().last().unwrap().bounds;
        assert_eq!(preview.y, nine.y);
        assert_eq!(preview.height, 2.5 * HOUR);
        if cancel {
            assert!(ui.viewport_pointer(Cancel));
            assert!(!ui.viewport_pointer(Release(x, y)));
            assert_eq!(ui.backgrounds(), before);
            assert!(ui.model().dock.agenda.form.is_none());
        } else {
            assert!(ui.viewport_pointer(Release(x, y)));
        }
    }
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(ui.input("calendar-composer-more", Input::Activate));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("expanded form")
    };
    let start = cal::at_hour(date, 9);
    let end = cal::at_hour(date, 11) + Span::minutes(30);
    assert_eq!(cal::parse_event_form_datetime(&f.start), Some(start));
    assert_eq!(cal::parse_event_form_datetime(&f.end), Some(end));
    ui.input("agenda-title", Input::Edit("Review".into()));
    ui.input("agenda-save", Input::Activate);
    assert_eq!(times(&ui.model().dock.agenda.events[0]), Some((start, end)));
}

#[test]
fn agenda_time_grid_scroll_modal_midnight_and_cancel() {
    let mut ui = empty_day();
    let frame = ui.node("slot-0-19").unwrap().bounds;
    let (x, y) = (frame.x + 4., frame.y + 3.);
    assert!(ui.scroll_at(x, y, -10000.));
    assert!(ui.node("slot-0-0").is_some());
    assert!(ui.node("slot-0-23").is_none());
    ui.resize(1280., 650.);
    assert!(ui.scroll_at(x, y, 10000.));
    assert!(ui.input("slot-0-23", Input::Activate));
    assert!(!ui.scroll_at(x, y, -40.));
    assert!(ui.input("agenda-title", Input::Edit("Last call".into())));
    assert!(ui.input("calendar-composer-more", Input::Activate));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("expanded form")
    };
    assert_eq!(f.event.title, "Last call");
    let date = Date::new(2026, 5, 12).unwrap();
    assert_eq!(
        cal::parse_event_form_datetime(&f.start),
        Some(cal::at_hour(date, 23))
    );
    assert_eq!(
        cal::parse_event_form_datetime(&f.end),
        Some(cal::at_hour(date + Span::days(1), 0))
    );
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.model().dock.agenda.events.is_empty());
    assert!(ui.node("slot-0-23").is_some());
}

#[test]
fn agenda_overlaps_are_separate_and_scroll_never_retargets_a_press() {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = date;
    a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 4))).unwrap());
    for (name, hour) in [("One", 4), ("Two", 4), ("Three", 22), ("All day", 0)] {
        let mut form = EventForm::at(cal::at_hour(date, hour));
        form.event.title = name.into();
        form.event.all_day = hour == 0;
        Arc::make_mut(&mut a.events).push(form.prepare().unwrap().0);
    }
    let mut ui = Session::new(model, 1280., 640.);
    ui.input("apps", Input::Activate);
    ui.input("apps-list", Input::Open(2));
    ui.input("calendar-day", Input::Activate);
    let schedule = ui.model().dock.agenda.blocks.clone();
    assert_eq!(schedule.events.len(), 3);
    assert_eq!(ui.model().dock.agenda.rows.items().len(), 4);
    let left = ui.node("block-0-0").unwrap();
    let before = left.control.button_binding().unwrap().clone();
    let r = left.bounds;
    let other = ui.node("block-0-1").unwrap().bounds;
    assert!(r.x + r.width <= other.x && r.y == other.y);
    assert!(ui.node("slot-0-4").is_none());
    assert!(ui.node("slot-0-5").is_some());
    assert!(ui.scroll_at(r.x + 2., r.y + 2., 10000.));
    assert!(Arc::ptr_eq(&schedule, &ui.model().dock.agenda.blocks));
    let last = ui.node("block-0-0").unwrap();
    assert_eq!(last.control.name(), "Three");
    assert!(last.control.button_binding().unwrap() != &before);
    assert!(ui.input("block-0-0", Input::Activate));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("open event")
    };
    assert_eq!(f.event.title, "Three");
}

#[test]
fn agenda_first_event_keeps_chosen_hour_when_the_list_appears() {
    for last in [false, true] {
        let mut ui = empty_day();
        let mut hours = SLOTS[0].iter().filter_map(|&key| {
            let frame = ui.node(key)?.bounds;
            (frame.height >= HOUR - 2.).then_some((key, frame))
        });
        let (key, frame) = if last {
            hours.next_back()
        } else {
            hours.next()
        }
        .unwrap();
        assert!(ui.input(key, Input::Activate));
        assert!(ui.input("agenda-title", Input::Edit("Pairing 🍊".into())));
        assert!(ui.input("agenda-title", Input::Activate));
        if cfg!(target_os = "macos") {
            assert!(ui.input("calendar-grid-events", Input::Activate));
        }
        assert!(ui.node("agenda-list").is_some());
        if cfg!(target_os = "macos") {
            assert!(ui.dismiss_dialog());
        }
        let block = ui
            .node("block-0-0")
            .expect("new event scrolled out of sight");
        assert!(block.bounds.height >= HOUR - 2.);
        if !last {
            assert_eq!(frame.y, block.bounds.y);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_multi_day_overflow_keeps_exclusive_end_and_preserves_focus() {
    let mut model = Sidebar::fixture();
    let day = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = day;
    a.test_now = EpochMs::new(instant(cal::at_hour(day, 10))).ok();
    for name in ["Planting", "Harvesting", "Shipping"] {
        let mut f = EventForm::at(cal::at_hour(day, 0));
        f.event.title = name.into();
        f.event.all_day = true;
        let mut event = f.prepare().unwrap().0;
        let end = cal::at_hour(day + Span::days(2), 0);
        event.end_at = end.format(STORED).to_string();
        event.end_at_ms = Some(instant(end));
        Arc::make_mut(&mut a.events).push(event);
    }
    let mut ui = Session::new(model, 1280., 780.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-week", Input::Activate));
    assert_eq!(ui.node("all-day-2-1").unwrap().control.name(), "+2 more");
    assert_eq!(ui.node("all-day-3-0").unwrap().control.name(), "Harvesting");
    assert!(ui.node("all-day-4-0").is_none());
    assert!(ui.input("all-day-3-0", Input::Activate));
    assert!(ui
        .node("calendar-card-when")
        .unwrap()
        .control
        .name()
        .contains("May 13, all day"));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("all-day-3-1", Input::Activate));
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    let id = ui.model().dock.agenda.rows.items()[2].id;
    assert!(ui.input("agenda-list", Input::Open(id)));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("Overflow entry should open the selected event")
    };
    assert_eq!(f.event.title, "Shipping");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("all-day-3-1"));
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_calendar_compact_heading_reserves_the_year_and_matches_week_boundaries() {
    let mut ui = review_week(9 * 60, 60, false);
    assert!(ui.input("toggle", Input::Activate));
    ui.resize(640., 380.);
    let heading = ui.node("agenda-heading-page").unwrap();
    assert!(
        heading.bounds.width >= 176.,
        "The compact week header clipped the year despite unused space"
    );
    assert_eq!(heading.control.name(), "May 3 to 9, 2026");
    assert!(ui.input("calendar-prev", Input::Activate));
    assert_eq!(
        ui.node("agenda-heading-page").unwrap().control.name(),
        "Apr 26 to May 2, 2026"
    );
    assert!(ui.input("calendar-day", Input::Activate));
    assert_eq!(
        ui.node("agenda-heading-page").unwrap().control.name(),
        "Apr 27, 2026"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_calendar_overflow_scopes_same_day_rows_and_opens_the_right_record() {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = date;
    a.test_now = EpochMs::new(instant(cal::at_hour(date, 10))).ok();
    for (name, day, hour) in [
        ("Picking", 0, 0),
        ("Delivery", 0, 0),
        ("Orchard", 0, 0),
        ("Review", 0, 8),
        ("Another day", 1, 0),
    ] {
        let mut f = EventForm::at(cal::at_hour(date + Span::days(day), hour));
        f.event.title = name.into();
        f.event.all_day = hour == 0;
        Arc::make_mut(&mut a.events).push(f.prepare().unwrap().0);
    }
    let mut ui = Session::new(model, 1280., 780.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-week", Input::Activate));
    assert!(ui.input("all-day-2-1", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!("agenda");
    };
    assert_eq!(
        rows.items().len(),
        4,
        "More on Tuesday exposed records from another date"
    );
    assert_eq!(
        rows.items()
            .iter()
            .map(|r| r.label.as_ref())
            .collect::<Vec<_>>(),
        ["Delivery", "Orchard", "Picking", "Review"]
    );
    let id = rows.items()[1].id;
    assert!(ui.input("agenda-list", Input::Open(id)));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("overflow entry")
    };
    assert_eq!(f.event.title, "Orchard");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("all-day-2-1"));
    assert_eq!(ui.node("all-day-2-0").unwrap().control.name(), "Delivery");
    assert!(ui.input("calendar-grid-events", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!("agenda");
    };
    assert_eq!(rows.items().len(), 5);
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_calendar_partial_hours_show_intact_labels_with_the_full_accessible_time() {
    let mut ui = review_week(9 * 60, 60, false);
    assert!(ui.input("toggle", Input::Activate));
    ui.resize(640., 380.);
    ui.dispatch(edit(Edit::ScrollTime(9. * HOUR + 15.)));
    let nine = ui
        .node("hour-9")
        .expect("visible hour has room for its label");
    assert!(
        nine.bounds.height >= 18.,
        "The top hour showed a cropped time label"
    );
    let event = ui.node("block-0-0").unwrap();
    assert!(event
        .control
        .accessibility_label()
        .unwrap()
        .contains("9:00"));
    let peel::Control::Button {
        style: Some(style), ..
    } = &event.control
    else {
        panic!("block style")
    };
    assert!(style.button_subtitle.is_none());
    assert!(ui.input(event.key, Input::Activate));
    assert_eq!(
        ui.node("calendar-card-title").unwrap().control.name(),
        "Review"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_month_exposes_provider_preview_and_the_selected_date_without_a_duplicate_strip() {
    let mut ui = review_week(9 * 60, 60, true);
    assert!(ui.input("calendar-month", Input::Activate));
    let button = ui
        .node("calendar-record-8-0")
        .expect("Month hid the invitation behind a count");
    assert!(button.bounds.height >= 24.);
    assert_eq!(button.control.name(), "Review");
    assert!(button
        .control
        .accessibility_label()
        .unwrap()
        .contains("Open Google event Review, read only"));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.input("calendar-record-8-0", Input::Activate));
    assert!(ui.node("calendar-card-details").is_some());
    assert!(ui.node("calendar-card-delete").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-record-8-0"));
    assert!(ui.input("calendar-cell-8", Input::Activate));
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    assert_eq!(
        ui.node("grid-events-title").unwrap().control.name(),
        "Monday, May 4"
    );
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.node("agenda-details").is_some());
    assert!(ui.node("agenda-save").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-cell-8"));
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_month_empty_cell_starts_a_nine_am_draft_and_restores_its_date() {
    let mut ui = review_week(9 * 60, 60, false);
    assert!(ui.input("calendar-month", Input::Activate));
    assert!(ui.input("calendar-cell-9", Input::Activate));
    assert!(
        ui.node("calendar-composer-when").is_some(),
        "Selecting an empty Month cell left the page instead of starting an event"
    );
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(ui.input("agenda-title", Input::Edit("Prune".into())));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-cell-9"));
    assert_eq!(ui.model().dock.agenda.events.len(), 1);
    assert!(ui.input("calendar-cell-9", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Water".into())));
    assert!(ui.input("calendar-composer-more", Input::Activate));
    let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
        panic!("new event")
    };
    assert_eq!(f.start, "2026-05-05T09:00");
    assert_eq!(f.end, "2026-05-05T10:00");
    assert!(ui.input("agenda-save", Input::Activate));
    assert_eq!(
        ui.node("calendar-record-9-0").unwrap().control.name(),
        "Water"
    );
    assert_eq!(ui.take_focus(), Some("calendar-cell-9"));
    assert!(ui.input("month-create-9", Input::Activate));
    assert!(ui.node("calendar-composer-when").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("month-create-9"));
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_month_overflow_respects_cell_height_and_keeps_due_tasks_reachable() {
    let mut model = Sidebar::fixture();
    let day = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = day;
    for (name, hour) in [
        ("Late", 19),
        ("Morning", 9),
        ("All day", 0),
        ("Afternoon", 13),
    ] {
        let mut f = EventForm::at(cal::at_hour(day, hour));
        f.event.title = name.into();
        f.event.all_day = hour == 0;
        Arc::make_mut(&mut a.events).push(f.prepare().unwrap().0);
    }
    let task = |id: &str, title: &str, due_date: &str| {
        Arc::new(serde_json::from_value::<Task>(serde_json::json!({
        "id":id,"title":title,"status":"todo","priority":"medium","due_date":due_date,"updated_at":0
    })).unwrap())
    };
    model.dock.board.items = Arc::new(vec![
        task("due", "Harvest", "2026-05-12"),
        task("later", "Deliver", "2026-05-13"),
    ]);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    let more = ui
        .node("calendar-more-16")
        .expect("Month had no per-day overflow action");
    assert_eq!(more.control.name(), "+3 more");
    assert_eq!(
        more.control.accessibility_label(),
        Some("Show 5 records on Tuesday, May 12")
    );
    assert_eq!(
        ui.node("calendar-record-16-0").unwrap().control.name(),
        "All day"
    );
    assert_eq!(
        ui.node("calendar-record-16-1").unwrap().control.name(),
        "Morning"
    );
    assert!(ui.node("calendar-record-16-2").is_none());
    assert!(ui.input("calendar-more-16", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!("day list")
    };
    assert_eq!(
        rows.items()
            .iter()
            .map(|item| item.label.as_ref())
            .collect::<Vec<_>>(),
        ["All day", "Morning", "Afternoon", "Late", "Harvest"]
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-more-16"));
    ui.resize(1280., 520.);
    assert!(ui.node("calendar-record-16-0").is_none());
    assert_eq!(
        ui.node("calendar-more-16").unwrap().control.name(),
        "+5 more"
    );
    assert!(ui.input("calendar-more-16", Input::Activate));
    ui.resize(1280., 365.);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-cell-16"));

    assert!(ui.node("calendar-more-16").is_none());
    assert!(ui.input("calendar-cell-16", Input::Activate));
    assert!(ui.dismiss_dialog());
    ui.resize(1280., 900.);
    assert_eq!(
        ui.node("calendar-record-17-0")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Open task Deliver, due this day")
    );
    assert!(ui.input("calendar-record-17-0", Input::Activate));
    assert!(ui.node("task-body").is_some());
    assert!(
        matches!(&ui.node("task-detail-title").unwrap().control,peel::Control::Field{value,..} if value=="Deliver")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_month_long_day_list_stops_continuing_events_at_midnight() {
    let mut model = Sidebar::fixture();
    let start = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = start;
    for i in 0..18 {
        let mut form = EventForm::at(cal::at_hour(start, 20));
        form.event.title = format!("Overnight {i:02}");
        form.end = "2026-05-14T00:00".into();
        Arc::make_mut(&mut a.events).push(form.prepare().unwrap().0);
    }
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.node("calendar-record-18-0").is_none());
    assert!(ui.input("calendar-cell-17", Input::Activate));
    let Some(peel::Control::List { rows, .. }) = ui.node("agenda-list").map(|node| &node.control)
    else {
        panic!("Month did not list continuing events")
    };
    assert_eq!(rows.items().len(), 18);
    assert_eq!(
        rows.items()[0].leading.as_deref(),
        Some("Continues"),
        "Month did not list continuing events"
    );
    let last = rows.items()[17].id;
    ui.resize(640., 380.);
    assert!(ui.dialog_bounds().unwrap().height <= 380.);
    assert!(ui.input("agenda-list", Input::Open(last)));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control,peel::Control::Field{value,..} if value=="Overnight 17")
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-cell-17"));
}
