use super::*;

#[gpui::test]
fn desktop_project_sidebar_create_select_and_delete_should_match_web_flow(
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
        workspace.active_view = AppView::Tasks;
        workspace.sidebar_visible = true;
        workspace.projects.clear();
        workspace.work_items.clear();
        workspace.selected_project_id = None;
        workspace.selected_work_item_id = None;
        workspace
            .dismiss_overlay(|overlay| matches!(overlay, Overlay::ProjectDeleteConfirm { .. }));
        cx.notify();
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-project-sidebar");
    assert_rendered_bounds(cx, "desktop-project-all");
    assert_rendered_bounds(cx, "desktop-project-new");

    click_debug_selector(cx, "desktop-project-new");
    cx.run_until_parked();

    let empty_project_id = workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.projects.len(), 1);
        let project = workspace
            .projects
            .first()
            .expect("new project should be appended");
        assert_eq!(project.name, "Project 1");
        assert_eq!(
            workspace.selected_project_id.as_deref(),
            Some(project.id.as_str())
        );
        project.id.clone()
    });

    let empty_row_selector = project_row_debug_selector(&empty_project_id);
    assert_rendered_bounds(cx, empty_row_selector);
    hover_debug_selector(cx, empty_row_selector);
    cx.run_until_parked();
    click_debug_selector(cx, project_delete_debug_selector(&empty_project_id));
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.projects.is_empty());
        assert!(workspace.work_items.is_empty());
        assert!(workspace.selected_project_id.is_none());
        assert!(workspace.project_delete_confirm_id().is_none());
    });

    click_debug_selector(cx, "desktop-project-new");
    cx.run_until_parked();

    let guarded_project_id = workspace.update_in(cx, |workspace, _window, cx| {
        let project_id = workspace
            .selected_project_id
            .clone()
            .expect("new project should be selected");
        workspace.work_items.push(DesktopWorkItem {
            source: None,
            id: "task-1".to_string(),
            project_id: Some(project_id.clone()),
            title: "Scoped task".to_string(),
            description: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::Medium,
            due_date: None,
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        });
        workspace.selected_work_item_id = None;
        cx.notify();
        project_id
    });
    cx.run_until_parked();

    let guarded_row_selector = project_row_debug_selector(&guarded_project_id);
    hover_debug_selector(cx, guarded_row_selector);
    cx.run_until_parked();
    click_debug_selector(cx, project_delete_debug_selector(&guarded_project_id));
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, _cx| {
        assert_eq!(
            workspace.project_delete_confirm_id(),
            Some(guarded_project_id.as_str())
        );
        assert_eq!(workspace.projects.len(), 1);
        assert_eq!(workspace.work_items.len(), 1);
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, _cx));
    });
    assert_rendered_bounds(cx, "desktop-project-delete-dialog");
    assert_rendered_bounds(cx, "desktop-project-delete-prompt");
    assert_rendered_bounds(cx, "desktop-project-delete-cancel");
    assert_rendered_bounds(cx, "desktop-project-delete-confirm");

    click_debug_selector(cx, "desktop-project-delete-cancel");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.project_delete_confirm_id().is_none());
        assert_eq!(workspace.projects.len(), 1);
        assert_eq!(workspace.work_items.len(), 1);
        assert_eq!(
            workspace.selected_project_id.as_deref(),
            Some(guarded_project_id.as_str())
        );
        assert!(workspace.selected_work_item_id.is_none());
    });

    hover_debug_selector(cx, guarded_row_selector);
    cx.run_until_parked();
    click_debug_selector(cx, project_delete_debug_selector(&guarded_project_id));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-project-delete-confirm");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.project_delete_confirm_id().is_none());
        assert!(workspace
            .projects
            .iter()
            .all(|project| project.id != guarded_project_id));
        assert!(workspace
            .work_items
            .iter()
            .all(|item| item.project_id.as_deref() != Some(guarded_project_id.as_str())));
        assert!(workspace.selected_project_id.is_none());
        assert!(workspace.selected_work_item_id.is_none());
    });
}

#[gpui::test]
fn desktop_task_detail_edit_select_close_and_delete_should_match_web_flow(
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
        workspace.work_items = vec![DesktopWorkItem {
            source: None,
            id: "task-1".to_string(),
            project_id: Some("project-1".to_string()),
            title: "Original task".to_string(),
            description: Some("Original description".to_string()),
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::Low,
            due_date: Some("2026-05-06".to_string()),
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        workspace.selected_project_id = None;
        workspace.selected_work_item_id = None;
        workspace.task_detail_menu_open = None;
        cx.notify();
    });
    cx.run_until_parked();

    let row_selector = task_row_debug_selector("task-1");
    assert_rendered_bounds(cx, row_selector);
    click_debug_selector(cx, row_selector);
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(workspace.selected_work_item_id.as_deref(), Some("task-1"));
        assert_eq!(
            workspace.task_detail_title_input.read(cx).value().as_ref(),
            "Original task"
        );
        assert_eq!(
            workspace
                .task_detail_description_input
                .read(cx)
                .value()
                .as_ref(),
            "Original description"
        );
        assert_eq!(
            workspace.task_detail_due_input.read(cx).value().as_ref(),
            "2026-05-06"
        );
    });
    assert_rendered_bounds(cx, "desktop-task-detail");
    assert_rendered_bounds(cx, "desktop-task-detail-title-input");
    assert_rendered_bounds(cx, "desktop-task-detail-description-input");
    assert_rendered_bounds(cx, "desktop-task-detail-due-picker");
    assert_rendered_bounds(cx, "desktop-task-detail-select-project");
    assert_rendered_bounds(cx, "desktop-task-detail-select-status");
    assert_rendered_bounds(cx, "desktop-task-detail-select-priority");

    click_debug_selector(cx, "desktop-task-detail-title-input");
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("Updated task");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-detail-description-input");
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("Updated description");
    cx.run_until_parked();

    // The due date is a picker now (web `DatePicker`): open it on the
    // value's month and click the 7th.
    click_debug_selector(cx, "desktop-task-detail-due-picker");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-date-picker-popover");
    click_debug_selector(cx, "desktop-date-picker-day-2026-05-07");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-date-picker-popover");

    workspace.update_in(cx, |workspace, _window, _cx| {
        let item = workspace
            .work_items
            .iter()
            .find(|item| item.id == "task-1")
            .expect("task should still exist");
        assert_eq!(item.title, "Updated task");
        assert_eq!(item.description.as_deref(), Some("Updated description"));
        assert_eq!(item.due_date.as_deref(), Some("2026-05-07"));
        assert!(item.updated_at > EpochMs::UNIX_EPOCH);
    });

    click_debug_selector(cx, "desktop-task-detail-status-chip-done");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        let item = workspace
            .work_items
            .iter()
            .find(|item| item.id == "task-1")
            .expect("task should still exist");
        assert_eq!(item.status, DesktopWorkItemStatus::Done);
    });

    click_debug_selector(cx, "desktop-task-detail-select-project");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-menu-project");
    click_debug_selector(cx, task_detail_project_option_debug_selector("project-2"));
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-detail-select-status");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-status-option-canceled");
    click_debug_selector(cx, "desktop-task-detail-status-option-canceled");
    cx.run_until_parked();

    click_debug_selector(cx, "desktop-task-detail-select-priority");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-priority-option-high");
    click_debug_selector(cx, "desktop-task-detail-priority-option-high");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.task_detail_menu_open, None);
        let item = workspace
            .work_items
            .iter()
            .find(|item| item.id == "task-1")
            .expect("task should still exist");
        assert_eq!(item.project_id.as_deref(), Some("project-2"));
        assert_eq!(item.status, DesktopWorkItemStatus::Canceled);
        assert_eq!(item.priority, DesktopPriority::High);
    });

    click_debug_selector(cx, "desktop-task-detail-close");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.selected_work_item_id, None);
        assert_eq!(workspace.task_detail_menu_open, None);
        assert_eq!(workspace.work_items.len(), 1);
    });

    click_debug_selector(cx, row_selector);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-delete");
    click_debug_selector(cx, "desktop-task-detail-delete");
    cx.run_until_parked();
    // Web: Delete task asks first (PM-29).
    assert_rendered_bounds(cx, "desktop-task-delete-dialog");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.work_items.len(), 1);
    });
    click_debug_selector(cx, "desktop-task-delete-confirm");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.work_items.is_empty());
        assert_eq!(workspace.selected_work_item_id, None);
        assert_eq!(workspace.task_detail_menu_open, None);
    });
    assert_no_rendered_bounds(cx, "desktop-task-delete-dialog");
}

#[gpui::test]
fn desktop_task_board_drop_handler_should_match_web_status_move_flow(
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
    cx.simulate_resize(gpui::size(gpui::px(1100.0), gpui::px(760.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Tasks;
        workspace.sidebar_visible = true;
        workspace.task_view_mode = DesktopTaskViewMode::Board;
        workspace.projects = vec![DesktopProject {
            id: "project-1".to_string(),
            name: "Alpha".to_string(),
        }];
        workspace.selected_project_id = Some("project-1".to_string());
        workspace.work_items = vec![DesktopWorkItem {
            source: None,
            id: "task-1".to_string(),
            project_id: Some("project-1".to_string()),
            title: "Drag me".to_string(),
            description: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: None,
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        workspace.selected_work_item_id = None;
        cx.notify();
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-task-board");
    let card_selector = task_card_debug_selector("task-1");
    let todo_selector = task_board_column_debug_selector(DesktopWorkItemStatus::Todo);
    let done_selector = task_board_column_debug_selector(DesktopWorkItemStatus::Done);
    assert_rendered_bounds(cx, card_selector);
    assert_rendered_bounds(cx, todo_selector);
    assert_rendered_bounds(cx, done_selector);
    let todo_bounds = cx
        .debug_bounds(todo_selector)
        .expect("todo column should have rendered bounds");
    let card_center = cx
        .debug_bounds(card_selector)
        .expect("todo card should have rendered bounds")
        .center();
    assert!(todo_bounds.contains(&card_center));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.update_work_item_status("task-1", DesktopWorkItemStatus::Done, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        let item = workspace
            .work_items
            .iter()
            .find(|item| item.id == "task-1")
            .expect("dragged task should still exist");
        assert_eq!(item.status, DesktopWorkItemStatus::Done);
        assert!(item.updated_at > EpochMs::UNIX_EPOCH);
        assert!(workspace.selected_work_item_id.is_none());
        assert!(workspace.task_detail_menu_open.is_none());
    });
    assert_rendered_bounds(cx, card_selector);
    let done_bounds = cx
        .debug_bounds(done_selector)
        .expect("done column should have rendered bounds");
    let card_center = cx
        .debug_bounds(card_selector)
        .expect("done card should have rendered bounds")
        .center();
    assert!(done_bounds.contains(&card_center));
}
