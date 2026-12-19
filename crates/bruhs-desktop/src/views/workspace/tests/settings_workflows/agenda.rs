use super::*;

#[gpui::test]
fn agenda_peel_project_delete_and_checkout_match_shipping_state(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let folder = DesktopProjectLocation {
        path: dir.path().to_string_lossy().into_owned(),
        name: "Example".to_owned(),
    };
    let (state, personal) = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Tasks;
        ws.remember_project(folder.clone(), cx);
        ws.create_project(cx);
        let personal = ws.selected_project_id.clone().unwrap();
        let linked = ws
            .project_list
            .project_id(&folder.path)
            .unwrap()
            .to_string();
        ws.work_items.clear();
        for (id, project_id, status) in [
            ("keep", linked, DesktopWorkItemStatus::Todo),
            ("closed", personal.clone(), DesktopWorkItemStatus::Done),
            ("open", personal.clone(), DesktopWorkItemStatus::Todo),
        ] {
            ws.work_items.push(DesktopWorkItem {
                source: None,
                id: id.into(),
                project_id: Some(project_id),
                title: id.into(),
                description: None,
                status,
                priority: DesktopPriority::Medium,
                due_date: (id == "keep").then(|| "2028-01-31".into()),
                planning: WorkItemPlanning::default(),
                updated_at: EpochMs::UNIX_EPOCH,
            });
        }
        ws.selected_work_item_id = None;
        cx.notify();
        (ws.snapshot(cx), personal)
    });
    cx.run_until_parked();
    let source = dir.path().join("shipping.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let key = u64::try_from(
        state
            .projects
            .iter()
            .position(|p| p.id == personal)
            .unwrap(),
    )
    .unwrap();
    assert!(ui.input("task-projects", Input::Open(key)));
    for cancel in [true, false] {
        hover_debug_selector(cx, project_row_debug_selector(&personal));
        cx.run_until_parked();
        click_debug_selector(cx, project_delete_debug_selector(&personal));
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-project-delete-prompt");
        assert!(ui.input("task-projects", Input::ContextMenu(key, "delete-project")));
        let prompt = workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.project_delete_confirm_id(), Some(personal.as_str()));
            project_delete_prompt(
                &ws.projects.iter().find(|p| p.id == personal).unwrap().name,
                super::super::super::tasks_ui::project_task_count(&ws.work_items, &personal),
            )
        });
        assert_eq!(ui.node("remove-prompt").unwrap().control.name(), prompt);
        let (selector, action) = if cancel {
            ("desktop-project-delete-cancel", "remove-cancel")
        } else {
            ("desktop-project-delete-confirm", "remove-confirm")
        };
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        assert!(ui.input(action, Input::Activate));
        assert_eq!(
            ui.node("tasks-heading").unwrap().control.name(),
            workspace.read_with(cx, |ws, _| ws
                .projects
                .iter()
                .find(|p| Some(&p.id) == ws.selected_project_id.as_ref())
                .map_or("All tasks".to_owned(), |p| p.name.clone()))
        );
    }
    click_debug_selector(cx, "desktop-choose-workspace-project");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.apply_thread_project(Some(folder.clone()), window, cx)
    });
    cx.run_until_parked();
    assert!(ui.input("task-folder", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit(folder.path.clone())));
    assert!(ui.input("project-filter", Input::Activate));
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_work_item_by_id("keep", window, cx)
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-title-input");
    assert_rendered_bounds(cx, "desktop-task-detail-description-input");
    let title = "Updated 🍊";
    let description = "First line\n東京";
    let due = "2028-02-29";
    click_debug_selector(cx, "desktop-task-detail-due-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-date-picker-next");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-date-picker-day-2028-02-29");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-date-picker-popover");
    workspace.update_in(cx, |ws, _, cx| {
        ws.update_selected_work_item_title(title.into(), cx);
        ws.update_selected_work_item_description(description.into(), cx);
        ws.update_work_item_priority("keep", DesktopPriority::High, cx);
        ws.cycle_selected_work_item_estimate(cx);
        ws.cycle_selected_work_item_recurrence(cx);
        ws.update_selected_work_item_planning_text(true, "Release".into(), cx);
        ws.update_selected_work_item_planning_text(false, "QA".into(), cx);
    });
    cx.run_until_parked();
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-detail-title", Input::Edit(title.into())));
    assert!(ui.input("task-body", Input::Edit(description.into())));
    assert!(ui.input("task-detail-due-picker", Input::Activate));
    assert!(ui.input("next-month", Input::Activate));
    assert!(ui.input("day-29", Input::Activate));
    let high = bruhs_models::models::Priority::all()
        .iter()
        .position(|p| *p == bruhs_models::models::Priority::High)
        .and_then(|i| u64::try_from(i).ok())
        .unwrap();
    assert!(ui.input("task-detail-priority", Input::Activate));
    assert!(ui.input("task-detail-menu", Input::Open(high)));
    assert!(ui.input("task-estimate", Input::Activate));
    assert!(ui.input("task-repeat", Input::Activate));
    assert!(ui.input("task-cycle", Input::Edit("Release".into())));
    assert!(ui.input("task-waiting-on", Input::Edit("QA".into())));
    let (open, waiting) = workspace.read_with(cx, |ws, _| {
        (
            ws.open_task_counts().0,
            ws.task_view_count(super::super::super::tasks_sidebar_ui::TaskView::WaitingOn),
        )
    });
    assert_eq!((open, waiting), (1, 1));
    for (key, expected) in [("task-all", open), ("task-waiting", waiting)] {
        let control = &ui.node(key).unwrap().control;
        let actual = control
            .accessibility_label()
            .unwrap_or_else(|| control.name())
            .split_whitespace()
            .next_back()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert_eq!(actual, expected, "{key}");
    }
    drop(ui);
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(saved.work_items.len(), 1);
    assert_eq!(reference.work_items.len(), 1);
    let a = &saved.work_items[0];
    let b = &reference.work_items[0];
    assert_eq!(a.title, title);
    assert_eq!(a.title, b.title);
    assert_eq!(a.description, b.description);
    assert_eq!(a.priority, b.priority);
    assert_eq!(a.due_date.as_deref(), Some(due));
    assert_eq!(a.due_date, b.due_date);
    assert_eq!(a.planning, b.planning);
    assert_eq!(saved.work_items[0].id, reference.work_items[0].id);
    assert_eq!(saved.selected_project_id, saved.work_items[0].project_id);
    assert_eq!(saved.selected_project_id, reference.selected_project_id);
    assert_eq!(
        saved.active_project.unwrap().path,
        reference.active_project.unwrap().path
    );
    assert_eq!(
        saved.projects.iter().map(|p| &p.id).collect::<Vec<_>>(),
        reference.projects.iter().map(|p| &p.id).collect::<Vec<_>>()
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn agenda_peel_board_drag_matches_shipping_repeating_task(cx: &mut gpui::TestAppContext) {
    use peel::{Input, RowPointer, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Tasks;
        ws.task_view_mode = DesktopTaskViewMode::Board;
        ws.selected_project_id = None;
        ws.selected_work_item_id = None;
        ws.work_items = vec![DesktopWorkItem {
            id: "daily".into(),
            title: "Review".into(),
            description: None,
            source: None,
            project_id: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: Some("2028-01-31".into()),
            planning: WorkItemPlanning {
                recurrence: Some(bruhs_models::RecurrenceRule::Daily),
                ..Default::default()
            },
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("board.json");
    let copy = dir.path().join("copy.json");
    super::super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));

    let from = rendered_bounds(cx, task_card_debug_selector("daily")).center();
    let to = rendered_bounds(
        cx,
        task_board_column_debug_selector(DesktopWorkItemStatus::Done),
    );
    let end = gpui::point(to.center().x, to.top() + px(15.));
    let left = gpui::MouseButton::Left;
    cx.simulate_mouse_down(from, left, gpui::Modifiers::default());
    for p in [gpui::point(from.x + px(18.), from.y), end] {
        cx.simulate_mouse_move(p, Some(left), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(end, left, gpui::Modifiers::default());
    cx.run_until_parked();
    let reference = workspace.read_with(cx, |ws, cx| {
        assert!(ws.selected_work_item_id.is_none());
        assert_eq!(ws.work_items.len(), 1);
        assert_eq!(ws.work_items[0].status, DesktopWorkItemStatus::Done);
        ws.snapshot(cx)
    });
    let a = ui.node("board-todo").unwrap().bounds;
    let b = ui.node("board-done-title").unwrap().bounds;
    assert!(ui.row_pointer(RowPointer::Press("board-todo", 0, a.x + 48., a.y + 10.)));
    assert!(ui.row_pointer(RowPointer::Move(b.x + 30., b.y + 10.)));
    assert!(ui.row_pointer(RowPointer::Release(b.x + 30., b.y + 10.)));
    assert_eq!(ui.node("board-done").unwrap().selected, None);
    assert!(ui.node("task-body").is_none());
    drop(ui);
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.work_items.len(), 1);
    let a = &saved.work_items[0];
    let b = &reference.work_items[0];
    assert_eq!(a.id, b.id);
    assert_eq!(a.status, b.status);
    assert_eq!(a.planning, b.planning);
    assert_eq!(a.due_date, b.due_date);
    assert!(a.updated_at > EpochMs::UNIX_EPOCH);
}

#[gpui::test]
fn agenda_find_time_matches_shipping_slot_and_task_link(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Calendar;
        ws.calendar_rail_hidden = false;
        ws.calendar_events.clear();
        let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
        let rule = &mut ws.scheduling_preferences.availability[0];
        rule.weekdays = vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
        rule.start_minute = 8 * 60;
        rule.end_minute = 9 * 60;
        ws.work_items = vec![DesktopWorkItem {
            id: "review".into(),
            title: "Draft review".into(),
            description: None,
            source: None,
            project_id: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: None,
            planning: WorkItemPlanning {
                estimate_minutes: Some(10),
                ..Default::default()
            },
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    super::super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    workspace.update_in(cx, |ws, _, cx| ws.adjust_availability(true, 30, cx));
    cx.run_until_parked();
    click_debug_selector(
        cx,
        leaked_debug_selector(format!(
            "desktop-calendar-rail-task-find-{}",
            super::super::super::element_key("review")
        )),
    );
    cx.run_until_parked();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(reference.calendar_events.len(), 1);
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("availability-start-plus", Input::Activate));
    assert!(ui.input("calendar-find-0", Input::Activate));
    assert!(ui.node("calendar-rail-empty").is_some());
    drop(ui);
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    for result in [&reference, &saved] {
        assert_eq!(
            result.scheduling_preferences.availability[0].start_minute,
            510
        );
        assert_eq!(result.calendar_events.len(), 1);
        let event = &result.calendar_events[0];
        let task = &result.work_items[0];
        assert_eq!(
            task.planning.time_block_event_ids,
            std::slice::from_ref(&event.id)
        );
        assert_eq!(task.status, DesktopWorkItemStatus::Todo);
        assert!(task.updated_at > EpochMs::UNIX_EPOCH);
        assert_eq!(
            event.end_at_ms.unwrap() - event.start_at_ms.unwrap(),
            900_000
        );
    }
    let a = &reference.calendar_events[0];
    let b = &saved.calendar_events[0];
    assert_eq!(
        (&a.title, &a.notes, &a.color, a.all_day),
        (&b.title, &b.notes, &b.color, b.all_day)
    );
    assert_eq!((a.start_at_ms, a.end_at_ms), (b.start_at_ms, b.end_at_ms));
    assert_eq!((&a.start_at, &a.end_at), (&b.start_at, &b.end_at));
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn agenda_booking_matches_the_shipping_calendar_and_buffers(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let snapshot = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Calendar;
        ws.calendar_rail_hidden = false;
        ws.work_items.clear();
        ws.calendar_events.clear();
        let mut link = bruhs_models::SchedulingLink::new("Intro", 30);
        link.buffer_before_minutes = 10;
        link.buffer_after_minutes = 5;
        let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
        ws.scheduling_preferences.availability[0].weekdays =
            vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
        ws.scheduling_preferences.links = vec![link];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    super::super::super::write_desktop_state_atomically(&source, &snapshot, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    click_debug_selector(cx, "desktop-scheduling-link-open-0");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-booking-page");
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("booking-links", Input::Open(0)));
    assert!(ui.node("apps").is_none());
    assert_eq!(ui.take_focus(), Some("booking-name"));
    for width in [600u16, 640] {
        cx.simulate_resize(gpui::size(px(f32::from(width)), px(900.)));
        cx.run_until_parked();
        ui.resize(f64::from(width), 900.);
        let side_by_side = rendered_bounds(cx, "desktop-booking-slot-0").top()
            == rendered_bounds(cx, "desktop-booking-slot-1").top();
        assert_eq!(side_by_side, width == 640);
        assert_eq!(
            ui.node("booking-slot-0").unwrap().bounds.y
                == ui.node("booking-slot-1").unwrap().bounds.y,
            side_by_side
        );
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.booking
            .name
            .update(cx, |input, cx| input.set_value("Ada", window, cx));
    });
    click_debug_selector(cx, "desktop-booking-slot-0");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-booking-status");
    assert!(ui.input("booking-name", Input::Edit("Ada".into())));
    assert!(ui.input("booking-slot-0", Input::Activate));
    assert!(ui.node("booking-slot-0").is_none());
    drop(ui);
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.calendar_events.len(), 1);
    let a = &saved.calendar_events[0];
    let b = &reference.calendar_events[0];
    assert_eq!(a.title, "Intro, Ada");
    assert_eq!(
        (&a.title, &a.color, &a.notes),
        (&b.title, &b.color, &b.notes)
    );
    assert_eq!((a.start_at_ms, a.end_at_ms), (b.start_at_ms, b.end_at_ms));
    assert_eq!(a.end_at_ms.unwrap() - a.start_at_ms.unwrap(), 45 * 60_000);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}
