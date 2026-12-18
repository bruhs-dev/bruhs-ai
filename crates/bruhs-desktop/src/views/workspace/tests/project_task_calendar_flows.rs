use super::*;

#[gpui::test]
fn desktop_project_picker_select_current_should_attach_to_current_thread(
    cx: &mut gpui::TestAppContext,
) {
    let Some(home) = home_dir_path().and_then(|path| fs::canonicalize(path).ok()) else {
        return;
    };
    let Ok(cwd) = std::env::current_dir().and_then(fs::canonicalize) else {
        return;
    };
    if !cwd.starts_with(&home) {
        return;
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let project_dir = cwd.join("target").join(format!(
        "desktop-project-picker-current-test-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&project_dir).expect("test project directory should be creatable");
    let project_path = fs::canonicalize(&project_dir)
        .expect("test project directory should be canonicalizable")
        .to_string_lossy()
        .to_string();
    let project_name = project_dir
        .file_name()
        .expect("test project directory should have a name")
        .to_string_lossy()
        .to_string();

    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");

    let mut initial_thread_count = 0;
    let mut initial_thread_id = None;
    let project_path_for_open = project_path.clone();
    workspace.update_in(cx, |workspace, window, cx| {
        initial_thread_count = workspace.threads.len();
        initial_thread_id = workspace.active_thread_id.clone();
        workspace.open_project_picker(&OpenProjectPicker, window, cx);
        workspace.browse_project_folder(&project_path_for_open, window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.project_picker_visible());
        assert_eq!(workspace.project_picker_current_path, project_path);
        assert_eq!(workspace.project_picker_current_name, project_name);
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");
    assert_rendered_bounds(cx, "desktop-project-select-current");
    assert_rendered_bounds(cx, "desktop-project-picker-native");

    click_debug_selector(cx, "desktop-project-select-current");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(!workspace.project_picker_visible());
        assert_eq!(workspace.threads.len(), initial_thread_count);
        assert_eq!(workspace.active_thread_id, initial_thread_id);

        let active_project = workspace
            .active_project
            .as_ref()
            .expect("selecting current folder should set an active project");
        assert_eq!(active_project.path, project_path);
        assert_eq!(active_project.name, project_name);
        assert_eq!(
            workspace
                .recent_projects
                .first()
                .expect("selected project should be pushed to recents")
                .path,
            project_path
        );

        let active_thread = workspace
            .active_thread()
            .expect("selecting a project should keep the active thread");
        assert_eq!(active_thread.project_name, project_name);
        assert_eq!(active_thread.project_path, project_path);
        let active_chat = active_thread.chat.read(cx);
        assert_eq!(active_chat.project_path, project_path);
        assert!(active_chat.project_scoped);
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_project_picker(&OpenProjectPicker, window, cx);
        workspace.browse_project_folder(&project_path, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("new-folder");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        let created = project_dir.join("new-folder");
        assert!(created.is_dir());
        assert!(!workspace.project_picker_visible());
        assert_eq!(workspace.active_thread_id, initial_thread_id);
        assert_eq!(
            workspace.active_project.as_ref().unwrap().path,
            created.to_string_lossy()
        );
    });

    let _ = fs::remove_dir_all(&project_dir);
}

#[gpui::test]
fn desktop_project_picker_directory_clicks_should_match_web_browse_and_select_flow(
    cx: &mut gpui::TestAppContext,
) {
    let Some(home) = home_dir_path().and_then(|path| fs::canonicalize(path).ok()) else {
        return;
    };
    let Ok(cwd) = std::env::current_dir().and_then(fs::canonicalize) else {
        return;
    };
    if !cwd.starts_with(&home) {
        return;
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root_dir = cwd.join("target").join(format!(
        "desktop-project-picker-dir-test-{}-{unique}",
        std::process::id()
    ));
    let child_dir = root_dir.join("alpha-project");
    fs::create_dir_all(&child_dir).expect("test directory tree should be creatable");
    let root_path = fs::canonicalize(&root_dir)
        .expect("test root directory should be canonicalizable")
        .to_string_lossy()
        .to_string();
    let child_path = fs::canonicalize(&child_dir)
        .expect("test child directory should be canonicalizable")
        .to_string_lossy()
        .to_string();

    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");

    let mut initial_thread_count = 0;
    let mut initial_thread_id = None;
    let root_path_for_open = root_path.clone();
    workspace.update_in(cx, |workspace, window, cx| {
        initial_thread_count = workspace.threads.len();
        initial_thread_id = workspace.active_thread_id.clone();
        workspace.open_project_picker(&OpenProjectPicker, window, cx);
        workspace.browse_project_folder(&root_path_for_open, window, cx);
    });
    cx.run_until_parked();

    let child_selector = project_dir_debug_selector(&child_path);
    assert_rendered_bounds(cx, child_selector);
    click_debug_selector(cx, child_selector);
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.project_picker_visible());
        assert_eq!(workspace.project_picker_current_path, child_path);
        assert!(workspace.active_project.is_none());
        assert_eq!(workspace.threads.len(), initial_thread_count);
    });
    assert_rendered_bounds(cx, "desktop-project-parent");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.browse_project_folder(&root_path, window, cx);
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, child_selector);
    cx.simulate_input("alp");
    cx.run_until_parked();
    assert_rendered_bounds(cx, child_selector);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(
            workspace
                .project_picker_path_input
                .focus_handle(cx)
                .is_focused(window),
            "Tab completes the path and leaves the caret in it"
        );
    });
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(workspace.project_picker_current_path, child_path);
        assert!(workspace
            .project_picker_path_input
            .read(cx)
            .value()
            .trim_end_matches(['/', '\\'])
            .ends_with("alpha-project"));
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(!workspace.project_picker_visible());
        assert_eq!(workspace.threads.len(), initial_thread_count);
        assert_eq!(workspace.active_thread_id, initial_thread_id);
        let active_project = workspace
            .active_project
            .as_ref()
            .expect("Enter should select the completed path");
        assert_eq!(active_project.path, child_path);
        assert_eq!(active_project.name, "alpha-project");
        let active_thread = workspace
            .active_thread()
            .expect("selecting a directory should keep the active thread");
        assert_eq!(active_thread.project_name, "alpha-project");
        assert_eq!(active_thread.project_path, child_path);
        assert_eq!(active_thread.chat.read(cx).project_path, child_path);
    });

    let _ = fs::remove_dir_all(&root_dir);
}

#[gpui::test]
fn desktop_task_create_dialog_submit_should_match_web_work_item_fields(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    cx.simulate_resize(gpui::size(gpui::px(1_000.0), gpui::px(1_000.0)));

    let mut initial_item_count = 0;
    workspace.update_in(cx, |workspace, window, cx| {
        initial_item_count = workspace.work_items.len();
        workspace.projects.push(DesktopProject {
            id: "project-1".to_string(),
            name: "Alpha".to_string(),
        });
        workspace.selected_project_id = Some("project-1".to_string());
        workspace.open_task_create(window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.task_create_visible());
        assert_eq!(
            workspace.task_create_project_id.as_deref(),
            Some("project-1")
        );
        assert_eq!(workspace.task_create_status, DesktopWorkItemStatus::Backlog);
        assert_eq!(workspace.task_create_priority, DesktopPriority::None);
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
    assert_rendered_bounds(cx, "desktop-task-create-dialog");
    assert_rendered_bounds(cx, "desktop-task-create-select-project");
    assert_rendered_bounds(cx, "desktop-task-create-select-status");
    assert_rendered_bounds(cx, "desktop-task-create-select-priority");

    click_debug_selector(cx, "desktop-task-create-submit");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-create-title-error");
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.task_create_visible());
        assert_eq!(workspace.work_items.len(), initial_item_count);
        assert_eq!(
            workspace.task_create_error.as_deref(),
            Some("Title is required.")
        );
        assert!(workspace
            .task_create_title_input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx));
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.task_create_title_input.update(cx, |input, cx| {
            input.set_value("Ship task parity", window, cx);
        });
        workspace
            .task_create_description_input
            .update(cx, |input, cx| {
                input.set_value("Created through the desktop task dialog", window, cx);
            });
        workspace.task_create_due_input.update(cx, |input, cx| {
            input.set_value("2026-05-06", window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-create-select-status");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.task_create_menu_open(),
            Some(TaskCreateMenu::Status)
        );
    });
    assert_rendered_bounds(cx, "desktop-task-create-status-option-in_progress");
    click_debug_selector(cx, "desktop-task-create-status-option-in_progress");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-create-select-priority");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-create-priority-option-high");
    click_debug_selector(cx, "desktop-task-create-priority-option-high");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-create-submit");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.task_create_visible());
        assert_eq!(workspace.work_items.len(), initial_item_count + 1);
        let item = workspace
            .work_items
            .last()
            .expect("submitting should append a work item");
        assert_eq!(item.title, "Ship task parity");
        assert_eq!(
            item.description.as_deref(),
            Some("Created through the desktop task dialog")
        );
        assert_eq!(item.due_date.as_deref(), Some("2026-05-06"));
        assert_eq!(item.project_id.as_deref(), Some("project-1"));
        assert_eq!(item.status, DesktopWorkItemStatus::InProgress);
        assert_eq!(item.priority, DesktopPriority::High);
        assert!(workspace.selected_work_item_id.is_none());
    });
}

#[gpui::test]
fn desktop_tasks_header_controls_should_match_web_flow(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Tasks;
        workspace.sidebar_visible = true;
        workspace.projects = vec![
            DesktopProject {
                id: "project-1".to_string(),
                name: "Alpha".to_string(),
            },
            DesktopProject {
                id: "project-2".to_string(),
                name: "Beta".to_string(),
            },
        ];
        workspace.work_items = vec![
            DesktopWorkItem {
                source: None,
                id: "task-alpha".to_string(),
                project_id: Some("project-1".to_string()),
                title: "Alpha task".to_string(),
                description: None,
                status: DesktopWorkItemStatus::Todo,
                priority: DesktopPriority::Medium,
                due_date: None,
                planning: WorkItemPlanning::default(),
                updated_at: EpochMs::UNIX_EPOCH,
            },
            DesktopWorkItem {
                source: None,
                id: "task-beta".to_string(),
                project_id: Some("project-2".to_string()),
                title: "Beta task".to_string(),
                description: None,
                status: DesktopWorkItemStatus::Todo,
                priority: DesktopPriority::Medium,
                due_date: None,
                planning: WorkItemPlanning::default(),
                updated_at: EpochMs::UNIX_EPOCH,
            },
        ];
        workspace.selected_project_id = Some("project-1".to_string());
        workspace.selected_work_item_id = None;
        workspace.task_view_mode = DesktopTaskViewMode::List;
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::TaskCreate { .. }));
        cx.notify();
    });
    cx.run_until_parked();

    let alpha_row = task_row_debug_selector("task-alpha");
    let beta_row = task_row_debug_selector("task-beta");
    let alpha_card = task_card_debug_selector("task-alpha");
    let beta_card = task_card_debug_selector("task-beta");

    assert_rendered_bounds(cx, "desktop-task-view-list");
    assert_rendered_bounds(cx, "desktop-task-view-board");
    assert_rendered_bounds(cx, "desktop-task-open-create");
    assert_rendered_bounds(cx, alpha_row);
    assert_no_rendered_bounds(cx, beta_row);
    assert_no_rendered_bounds(cx, "desktop-task-board");

    click_debug_selector(cx, "desktop-task-view-board");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.task_view_mode, DesktopTaskViewMode::Board);
    });
    assert_rendered_bounds(cx, "desktop-task-board");
    assert_rendered_bounds(cx, alpha_card);
    assert_no_rendered_bounds(cx, beta_card);

    click_debug_selector(cx, "desktop-task-view-list");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.task_view_mode, DesktopTaskViewMode::List);
    });
    assert_rendered_bounds(cx, alpha_row);
    assert_no_rendered_bounds(cx, beta_row);

    click_debug_selector(cx, "desktop-task-open-create");
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-task-create-dialog");
    workspace.update_in(cx, |workspace, window, cx| {
        assert_eq!(workspace.active_view, AppView::Tasks);
        assert!(workspace.task_create_visible());
        assert_eq!(
            workspace.task_create_project_id.as_deref(),
            Some("project-1")
        );
        assert!(workspace.selected_work_item_id.is_none());
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
}

#[gpui::test]
fn desktop_event_create_dialog_submit_should_match_web_calendar_event_fields(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    cx.simulate_resize(gpui::size(gpui::px(1_000.0), gpui::px(1_000.0)));

    let mut initial_event_count = 0;
    workspace.update_in(cx, |workspace, window, cx| {
        initial_event_count = workspace.calendar_events.len();
        workspace.open_event_create(Some(dt(2026, 5, 6, 9, 15)), window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert_eq!(workspace.event_create_color, "persimmon");
        assert!(!workspace.event_create_all_day);
        assert_eq!(
            workspace.event_create_start_input.read(cx).value().as_ref(),
            "2026-05-06T09:15"
        );
        assert_eq!(
            workspace.event_create_end_input.read(cx).value().as_ref(),
            "2026-05-06T10:15"
        );
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
    assert_rendered_bounds(cx, "desktop-event-create-dialog");
    assert_rendered_bounds(cx, "desktop-event-create-all-day");
    assert_rendered_bounds(cx, "desktop-event-color-select");

    click_debug_selector(cx, "desktop-event-create-submit");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-event-create-title-error");
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(workspace.calendar_events.len(), initial_event_count);
        assert_eq!(
            workspace.event_create_error.as_deref(),
            Some("Title is required.")
        );
        assert!(workspace
            .event_create_title_input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx));
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.event_create_title_input.update(cx, |input, cx| {
            input.set_value("Calendar parity check", window, cx);
        });
        workspace.event_create_notes_input.update(cx, |input, cx| {
            input.set_value("Created through the desktop event dialog", window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-event-create-all-day");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-event-color-select");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-event-color-option-pandan");
    click_debug_selector(cx, "desktop-event-color-option-pandan");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-event-create-submit");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.calendar_events.len(), initial_event_count + 1);
        let event = workspace
            .calendar_events
            .last()
            .expect("submitting should append a calendar event");
        assert_eq!(event.title, "Calendar parity check");
        assert_eq!(event.start_at, dt(2026, 5, 6, 0, 0));
        assert_eq!(event.end_at, dt(2026, 5, 7, 0, 0));
        assert!(event.all_day);
        assert_eq!(event.color.as_deref(), Some("pandan"));
        assert_eq!(
            event.notes.as_deref(),
            Some("Created through the desktop event dialog")
        );
        assert_eq!(workspace.selected_calendar_event_id, None);
    });
}

#[gpui::test]
fn desktop_event_edit_dialog_save_and_delete_should_match_web_flow(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_anchor = Date::new(2026, 5, 6).expect("test date should be valid");
        workspace.calendar_events.clear();
        workspace.calendar_events.push(DesktopCalendarEvent {
            id: "event-1".to_string(),
            title: "Original title".to_string(),
            start_at: dt(2026, 5, 6, 9, 0),
            end_at: dt(2026, 5, 6, 10, 0),
            all_day: false,
            color: Some("persimmon".to_string()),
            notes: Some("Original notes".to_string()),
            ..Default::default()
        });
        workspace.open_event_edit("event-1".to_string(), window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(
            workspace.selected_calendar_event_id.as_deref(),
            Some("event-1")
        );
        assert_eq!(
            workspace.event_create_title_input.read(cx).value().as_ref(),
            "Original title"
        );
        assert_eq!(workspace.event_create_color, "persimmon");
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
    assert_rendered_bounds(cx, "desktop-event-create-dialog");
    assert_rendered_bounds(cx, "desktop-event-create-delete");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.event_create_title_input.update(cx, |input, cx| {
            input.set_value("Updated event", window, cx);
        });
        workspace.event_create_notes_input.update(cx, |input, cx| {
            input.set_value("Updated notes", window, cx);
        });
        workspace.event_create_start_input.update(cx, |input, cx| {
            input.set_value("2026-05-06T11:00", window, cx);
        });
        workspace.event_create_end_input.update(cx, |input, cx| {
            input.set_value("2026-05-06T12:30", window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-event-color-select");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-event-color-option-blueberry");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-event-create-submit");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert_eq!(workspace.calendar_events.len(), 1);
        let event = workspace
            .calendar_events
            .first()
            .expect("event should be updated in place");
        assert_eq!(event.id, "event-1");
        assert_eq!(event.title, "Updated event");
        assert_eq!(event.start_at, dt(2026, 5, 6, 11, 0));
        assert_eq!(event.end_at, dt(2026, 5, 6, 12, 30));
        assert_eq!(event.color.as_deref(), Some("blueberry"));
        assert_eq!(event.notes.as_deref(), Some("Updated notes"));

        workspace.open_event_edit("event-1".to_string(), window, cx);
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-event-create-delete");
    click_debug_selector(cx, "desktop-event-create-delete");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert!(workspace.calendar_events.is_empty());
    });
}

#[gpui::test]
fn desktop_calendar_navigation_and_create_entrypoints_should_match_web_flow(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Month;
        workspace.calendar_anchor = Date::new(2026, 5, 6).expect("test date should be valid");
        workspace.calendar_events.clear();
        workspace.selected_calendar_event_id = None;
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        cx.notify();
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-calendar-page");
    assert_rendered_bounds(cx, "desktop-calendar-title");
    assert_rendered_bounds(cx, "desktop-calendar-month");
    assert_rendered_bounds(cx, "desktop-calendar-mode-month");
    assert_rendered_bounds(cx, "desktop-calendar-prev");
    assert_rendered_bounds(cx, "desktop-calendar-today");
    assert_rendered_bounds(cx, "desktop-calendar-next");
    assert_rendered_bounds(cx, "desktop-calendar-new-event");

    click_debug_selector(cx, "desktop-calendar-next");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.calendar_anchor,
            Date::new(2026, 6, 6).expect("test date should be valid")
        );
        assert_eq!(workspace.calendar_title(), "June 2026");
    });

    click_debug_selector(cx, "desktop-calendar-prev");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.calendar_anchor,
            Date::new(2026, 5, 6).expect("test date should be valid")
        );
        assert_eq!(workspace.calendar_title(), "May 2026");
    });

    click_debug_selector(cx, "desktop-calendar-mode-week");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-7");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.calendar_mode, DesktopCalendarMode::Week);
        assert_eq!(workspace.calendar_title(), "May 3 to 9, 2026");
    });

    click_debug_selector(cx, "desktop-calendar-next");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.calendar_anchor,
            Date::new(2026, 5, 13).expect("test date should be valid")
        );
        assert_eq!(workspace.calendar_title(), "May 10 to 16, 2026");
    });

    click_debug_selector(cx, "desktop-calendar-mode-day");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-1");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.calendar_mode, DesktopCalendarMode::Day);
        assert_eq!(workspace.calendar_title(), "May 13, 2026");
    });

    click_debug_selector(cx, "desktop-calendar-prev");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.calendar_anchor,
            Date::new(2026, 5, 12).expect("test date should be valid")
        );
        assert_eq!(workspace.calendar_title(), "May 12, 2026");
    });

    click_debug_selector(cx, "desktop-calendar-today");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.calendar_anchor, super::super::today_date());
    });

    click_debug_selector(cx, "desktop-calendar-new-event");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert!(workspace
            .event_create_start_input
            .read(cx)
            .value()
            .contains('T'));
    });
    assert_rendered_bounds(cx, "desktop-event-create-dialog");
    click_debug_selector(cx, "desktop-event-create-cancel");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.calendar_mode = DesktopCalendarMode::Month;
        workspace.calendar_anchor = Date::new(2026, 5, 6).expect("test date should be valid");
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-day-2026-05-06");
    click_debug_selector(cx, "desktop-calendar-day-2026-05-06");
    cx.run_until_parked();
    more_options_from_calendar_composer(cx);
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(
            workspace.event_create_start_input.read(cx).value().as_ref(),
            "2026-05-06T09:00"
        );
        assert_eq!(
            workspace.event_create_end_input.read(cx).value().as_ref(),
            "2026-05-06T10:00"
        );
    });
    click_debug_selector(cx, "desktop-event-create-cancel");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.calendar_mode = DesktopCalendarMode::Day;
        workspace.calendar_anchor = Date::new(2026, 5, 12).expect("test date should be valid");
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-hour-2026-05-12-9");
    click_debug_selector(cx, "desktop-calendar-timegrid-hour-2026-05-12-9");
    cx.run_until_parked();
    more_options_from_calendar_composer(cx);
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.event_create_visible());
        assert_eq!(
            workspace.event_create_start_input.read(cx).value().as_ref(),
            "2026-05-12T09:00"
        );
        assert_eq!(
            workspace.event_create_end_input.read(cx).value().as_ref(),
            "2026-05-12T10:00"
        );
    });
}

#[gpui::test]
fn desktop_calendar_month_pills_should_match_web_click_flow(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    cx.simulate_resize(gpui::size(gpui::px(1120.0), gpui::px(760.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Month;
        workspace.calendar_anchor = Date::new(2026, 5, 6).expect("test date should be valid");
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        workspace.selected_calendar_event_id = None;
        workspace.selected_work_item_id = None;
        workspace.calendar_events = vec![DesktopCalendarEvent {
            id: "event-1".to_string(),
            title: "Design review".to_string(),
            start_at: dt(2026, 5, 6, 11, 0),
            end_at: dt(2026, 5, 6, 12, 0),
            all_day: false,
            color: Some("blueberry".to_string()),
            notes: None,
            ..Default::default()
        }];
        workspace.work_items = vec![DesktopWorkItem {
            source: None,
            id: "task-1".to_string(),
            project_id: None,
            title: "Ship calendar task marker".to_string(),
            description: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::Medium,
            due_date: Some("2026-05-06".to_string()),
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        cx.notify();
    });
    cx.run_until_parked();

    let event_pill = calendar_event_pill_debug_selector("event-1");
    let task_pill = calendar_task_pill_debug_selector("task-1");
    assert_rendered_bounds(cx, "desktop-calendar-day-2026-05-06");
    assert_rendered_bounds(cx, event_pill);
    assert_rendered_bounds(cx, task_pill);

    click_debug_selector(cx, event_pill);
    cx.run_until_parked();
    edit_from_calendar_card(cx);
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(workspace.active_view, AppView::Calendar);
        assert!(workspace.event_create_visible());
        assert_eq!(
            workspace.selected_calendar_event_id.as_deref(),
            Some("event-1")
        );
        assert_eq!(workspace.selected_work_item_id, None);
        assert_eq!(
            workspace.event_create_title_input.read(cx).value().as_ref(),
            "Design review"
        );
    });

    click_debug_selector(cx, "desktop-event-create-cancel");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.selected_calendar_event_id = None;
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        cx.notify();
    });
    cx.run_until_parked();

    click_debug_selector(cx, task_pill);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        // The due marker opens its task in Tasks, as the web does (CAL-14);
        // selecting it alone left the calendar on screen.
        assert_eq!(workspace.active_view, AppView::Tasks);
        assert!(workspace
            .task_detail_title_input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx));
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert_eq!(workspace.selected_work_item_id.as_deref(), Some("task-1"));
        assert_eq!(
            workspace.task_detail_title_input.read(cx).value().as_ref(),
            "Ship calendar task marker"
        );
    });
}

#[gpui::test]
fn desktop_calendar_timegrid_event_block_should_match_web_click_flow(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    cx.simulate_resize(gpui::size(gpui::px(1120.0), gpui::px(760.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Day;
        workspace.calendar_anchor = Date::new(2026, 5, 12).expect("test date should be valid");
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        workspace.selected_calendar_event_id = None;
        workspace.calendar_events = vec![DesktopCalendarEvent {
            id: "event-1".to_string(),
            title: "Timegrid review".to_string(),
            start_at: dt(2026, 5, 12, 9, 0),
            end_at: dt(2026, 5, 12, 10, 0),
            all_day: false,
            color: Some("pandan".to_string()),
            notes: Some("Review resize behavior".to_string()),
            ..Default::default()
        }];
        cx.notify();
    });
    cx.run_until_parked();

    let event_block = calendar_timegrid_event_debug_selector("event-1");
    let resize_handle = calendar_timegrid_event_resize_debug_selector("event-1");
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-1");
    assert_rendered_bounds(cx, event_block);
    assert_rendered_bounds(cx, resize_handle);

    click_debug_selector(cx, resize_handle);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.selected_calendar_event_id, None);
        assert_eq!(workspace.calendar_events.len(), 1);
    });

    click_debug_selector(cx, event_block);
    cx.run_until_parked();
    edit_from_calendar_card(cx);
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(workspace.active_view, AppView::Calendar);
        assert!(workspace.event_create_visible());
        assert_eq!(
            workspace.selected_calendar_event_id.as_deref(),
            Some("event-1")
        );
        assert_eq!(
            workspace.event_create_title_input.read(cx).value().as_ref(),
            "Timegrid review"
        );
        assert_eq!(
            workspace.event_create_start_input.read(cx).value().as_ref(),
            "2026-05-12T09:00"
        );
        assert_eq!(
            workspace.event_create_end_input.read(cx).value().as_ref(),
            "2026-05-12T10:00"
        );
    });
}

#[gpui::test]
fn desktop_calendar_timegrid_move_and_resize_should_match_web_state_flow(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    cx.simulate_resize(gpui::size(gpui::px(1120.0), gpui::px(760.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Week;
        workspace.calendar_anchor = Date::new(2026, 5, 4).expect("test date should be valid");
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        workspace.selected_calendar_event_id = None;
        workspace.calendar_events = vec![DesktopCalendarEvent {
            id: "event-1".to_string(),
            title: "Move across week".to_string(),
            start_at: dt(2026, 5, 4, 9, 0),
            end_at: dt(2026, 5, 4, 10, 30),
            all_day: false,
            color: Some("blueberry".to_string()),
            notes: None,
            ..Default::default()
        }];
        cx.notify();
    });
    cx.run_until_parked();

    let event_block = calendar_timegrid_event_debug_selector("event-1");
    let resize_handle = calendar_timegrid_event_resize_debug_selector("event-1");
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-7");
    assert_rendered_bounds(cx, "desktop-calendar-timegrid-hour-2026-05-06-13");
    assert_rendered_bounds(cx, event_block);
    let original_bounds = rendered_bounds(cx, event_block);

    workspace.update_in(cx, |workspace, _window, cx| {
        let event = workspace
            .calendar_events
            .iter_mut()
            .find(|event| event.id == "event-1")
            .expect("event should exist before move");
        assert!(move_timegrid_event_to(
            event,
            Date::new(2026, 5, 6).expect("test date should be valid"),
            DESKTOP_HOUR_ROW_PX * 13.18 + 8.0,
            8.0,
        ));
        workspace.persist_and_notify(cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        let event = workspace
            .calendar_events
            .iter()
            .find(|event| event.id == "event-1")
            .expect("event should still exist after move");
        assert_eq!(event.start_at, dt(2026, 5, 6, 13, 15));
        assert_eq!(event.end_at, dt(2026, 5, 6, 14, 45));
    });
    let moved_bounds = rendered_bounds(cx, event_block);
    let target_hour_bounds = rendered_bounds(cx, "desktop-calendar-timegrid-hour-2026-05-06-13");
    let moved_start_point = gpui::point(
        moved_bounds.center().x,
        moved_bounds.origin.y + gpui::px(2.0),
    );
    assert!(target_hour_bounds.contains(&moved_start_point));
    assert!(
        f32::from((moved_bounds.origin.x - original_bounds.origin.x).abs()) > DESKTOP_HOUR_ROW_PX,
        "moving across week columns should change the rendered x-position"
    );
    assert!(
        f32::from((moved_bounds.origin.y - original_bounds.origin.y).abs()) > DESKTOP_HOUR_ROW_PX,
        "moving to a later time should change the rendered y-position"
    );

    assert_rendered_bounds(cx, resize_handle);
    let height_before_resize = f32::from(rendered_bounds(cx, event_block).size.height);
    workspace.update_in(cx, |workspace, _window, cx| {
        let event = workspace
            .calendar_events
            .iter_mut()
            .find(|event| event.id == "event-1")
            .expect("event should exist before resize");
        assert!(resize_timegrid_event_end_to(
            event,
            Date::new(2026, 5, 6).expect("test date should be valid"),
            DESKTOP_HOUR_ROW_PX * 16.05,
        ));
        workspace.persist_and_notify(cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        let event = workspace
            .calendar_events
            .iter()
            .find(|event| event.id == "event-1")
            .expect("event should still exist after resize");
        assert_eq!(event.start_at, dt(2026, 5, 6, 13, 15));
        assert_eq!(event.end_at, dt(2026, 5, 6, 16, 0));
    });
    let height_after_resize = f32::from(rendered_bounds(cx, event_block).size.height);
    assert!(
        height_after_resize > height_before_resize,
        "resizing the end time should increase the rendered event height"
    );
    assert_rendered_bounds(cx, resize_handle);
}
