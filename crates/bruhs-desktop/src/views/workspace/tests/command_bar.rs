use super::*;

#[gpui::test]
fn desktop_palette_should_reopen_by_keyboard_after_escape_and_navigation(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        cx.bind_keys([
            gpui::KeyBinding::new("cmd-k", FocusCommandBar, None),
            gpui::KeyBinding::new("escape", super::super::CloseOverlays, None),
        ]);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        bruhs_ui::Root::new(workspace, window, cx)
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-command-palette");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-bar");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-command-bar");
    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-bar");
    click_debug_selector(cx, "desktop-command-action-nav-automations");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-command-bar");
    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-bar");
    for selector in [
        "desktop-command-action-nav-tasks",
        "desktop-command-action-nav-calendar",
        "desktop-command-action-nav-life",
        "desktop-command-action-nav-inbox",
        "desktop-command-action-nav-knowledge",
        "desktop-command-action-nav-people",
        "desktop-command-action-nav-search",
        "desktop-command-action-nav-chat",
    ] {
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "desktop-command-bar");
        cx.simulate_keystrokes("cmd-k");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-command-bar");
    }
    // The shortcut itself is also a dismissal path.
    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-command-bar");
    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-bar");
}

#[gpui::test]
fn desktop_command_bar_should_not_activate_calendar_content(cx: &mut gpui::TestAppContext) {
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

    let initial_event_count = workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.calendar_mode = DesktopCalendarMode::Day;
        workspace.dismiss_overlay(|overlay| matches!(overlay, Overlay::EventCreate { .. }));
        cx.notify();
        workspace.calendar_events.len()
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-page");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.command_bar_visible());
        assert!(!workspace.event_create_visible());
        assert_eq!(workspace.calendar_events.len(), initial_event_count);
    });
    assert_rendered_bounds(cx, "desktop-command-bar");
    assert_no_rendered_bounds(cx, "desktop-event-create-dialog");
}

#[gpui::test]
fn desktop_compact_layout_should_use_drawers_without_collapsing_main_content(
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
    // Below web's `sm` (640px) the sidebar, right panel and task detail are
    // all drawers; `breakpoint_tests` covers where each one docks.
    cx.simulate_resize(gpui::size(gpui::px(600.0), gpui::px(700.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = true;
        workspace.compact_sidebar_open = false;
        workspace.tasks_panel_visible = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-composer");
    assert_no_rendered_bounds(cx, "desktop-workspace-sidebar");

    // Compact: the drag strip carries the sidebar toggle above the chat.
    let sidebar_toggle = rendered_bounds(cx, "desktop-sidebar-toggle");
    #[cfg(target_os = "macos")]
    assert_eq!(
        sidebar_toggle.left() - rendered_bounds(cx, "desktop-workspace-navigation").left(),
        gpui::px(88.0),
    );
    let composer = rendered_bounds(cx, "desktop-composer");
    assert!(
        f32::from(sidebar_toggle.origin.y + sidebar_toggle.size.height)
            <= f32::from(composer.origin.y),
        "compact strip should sit above the chat"
    );

    click_debug_selector(cx, "desktop-sidebar-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-compact-sidebar-backdrop");
    assert_rendered_bounds(cx, "desktop-compact-sidebar-drawer");
    assert_rendered_bounds(cx, "desktop-workspace-sidebar");

    click_debug_selector(cx, "desktop-compact-sidebar-backdrop");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-compact-sidebar-drawer");
    assert_rendered_bounds(cx, "desktop-composer");

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.tasks_panel_visible = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-compact-tasks-panel");
    assert_rendered_bounds(cx, "desktop-composer");

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Tasks;
        workspace.tasks_panel_visible = false;
        workspace.projects = vec![DesktopProject {
            id: "project-1".to_string(),
            name: "Alpha".to_string(),
        }];
        workspace.selected_project_id = Some("project-1".to_string());
        workspace.work_items = vec![DesktopWorkItem {
            source: None,
            id: "task-1".to_string(),
            project_id: Some("project-1".to_string()),
            title: "Compact detail".to_string(),
            description: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::None,
            due_date: None,
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        workspace.selected_work_item_id = Some("task-1".to_string());
        workspace.compact_sidebar_open = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, task_row_debug_selector("task-1"));
    assert_rendered_bounds(cx, "desktop-compact-task-detail");
    assert_rendered_bounds(cx, "desktop-task-detail");
    assert_no_rendered_bounds(cx, "desktop-project-sidebar");

    click_debug_selector(cx, "desktop-sidebar-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-compact-sidebar-drawer");
    assert_rendered_bounds(cx, "desktop-workspace-sidebar");
}

#[gpui::test]
fn desktop_command_bar_filter_click_should_open_settings_like_web(cx: &mut gpui::TestAppContext) {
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
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
        workspace.command_input.update(cx, |input, cx| {
            input.set_value("settings", window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.command_bar_visible());
        assert!(!workspace.settings_visible());
        assert_eq!(
            workspace.command_input.read(cx).value().as_ref(),
            "settings"
        );
    });
    assert_rendered_bounds(cx, "desktop-command-bar");
    assert_rendered_bounds(cx, "desktop-command-action-settings");

    click_debug_selector(cx, "desktop-command-action-settings");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.command_bar_visible());
        assert!(workspace.settings_visible());
    });
    assert_rendered_bounds(cx, "desktop-settings-dialog");
    click_debug_selector(cx, "desktop-settings-nav-projects");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-project-start-folder");
}

#[gpui::test]
fn desktop_command_bar_actions_should_match_web_flow(cx: &mut gpui::TestAppContext) {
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
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = true;
        cx.notify();
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-command-bar");
    assert_rendered_bounds(cx, "desktop-command-action-nav-tasks");
    click_debug_selector(cx, "desktop-command-action-nav-tasks");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Tasks);
        assert!(!workspace.command_bar_visible());
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-nav-calendar");
    click_debug_selector(cx, "desktop-command-action-nav-calendar");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Calendar);
        assert!(!workspace.command_bar_visible());
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-nav-chat");
    click_debug_selector(cx, "desktop-command-action-nav-chat");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Chat);
        assert!(!workspace.command_bar_visible());
    });

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_input("project folder");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-open-project");
    click_debug_selector(cx, "desktop-command-action-open-project");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.command_bar_visible());
        assert!(workspace.project_picker_visible());
    });
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.close_transient_surfaces();
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
    });
    cx.run_until_parked();
    // The list scrolls past 320px now; filter first, like a user would.
    cx.simulate_input("new task");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-new-task");
    click_debug_selector(cx, "desktop-command-action-new-task");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Tasks);
        assert!(!workspace.command_bar_visible());
        assert!(workspace.task_create_visible());
    });
    assert_rendered_bounds(cx, "desktop-task-create-dialog");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.close_transient_surfaces();
        workspace.sidebar_visible = true;
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
        workspace.command_input.update(cx, |input, cx| {
            input.set_value("sidebar", window, cx);
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-toggle-sidebar");
    click_debug_selector(cx, "desktop-command-action-toggle-sidebar");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.command_bar_visible());
        assert!(!workspace.sidebar_visible);
    });
}

#[gpui::test]
fn desktop_palette_picker_back_restores_search_and_focus(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(640.0), px(480.0)));
    let threads_before = workspace.read_with(cx, |workspace, _| workspace.threads.len());

    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();
    cx.simulate_input("new project");
    cx.run_until_parked();
    let palette_footer = rendered_bounds(cx, "desktop-palette-footer");
    click_debug_selector(cx, "desktop-command-action-open-project");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-command-bar");
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");
    assert_eq!(
        rendered_bounds(cx, "desktop-palette-footer").size,
        palette_footer.size
    );
    assert!(workspace.read_with(cx, |workspace, _| workspace
        .blur_scrim
        .clear_bounds()
        .is_none()));
    click_debug_selector(cx, "desktop-project-cancel");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-open-project");
    workspace.update_in(cx, |workspace, window, cx| {
        assert_eq!(workspace.command_query(cx), "new project");
        assert!(workspace.command_input.focus_handle(cx).is_focused(window));
        workspace.command_input.update(cx, |input, cx| {
            input.set_value("new thread", window, cx);
        });
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-project-none");
    assert_eq!(
        rendered_bounds(cx, "desktop-palette-footer").size,
        palette_footer.size
    );
    assert_eq!(
        workspace.read_with(cx, |workspace, _| workspace.threads.len()),
        threads_before
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-action-new-thread");
    workspace.update_in(cx, |workspace, window, cx| {
        assert_eq!(workspace.command_query(cx), "new thread");
        assert!(workspace.command_input.focus_handle(cx).is_focused(window));
    });

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("up");
    press_key(cx, "enter");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-project-picker-dialog");
    assert_no_rendered_bounds(cx, "desktop-command-bar");
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.threads.len(), threads_before + 1);
        assert!(workspace.active_thread().unwrap().project_name.is_empty());
    });
}

#[gpui::test]
fn desktop_new_project_and_thread_search_and_dismiss_on_backdrop(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(640.0), px(480.0)));
    let projects = bruhs_os::temp::Builder::new()
        .prefix("bruhs-picker-fixture")
        .tempdir_in(home_dir_path().expect("home directory"))
        .expect("project fixtures");
    let project_path = |name| {
        let path = projects.path().join(name);
        fs::create_dir(&path).unwrap();
        fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    let design_path = project_path("brand");
    let api_path = project_path("service");
    let design_row = leaked_debug_selector(format!(
        "desktop-project-recent-{}",
        super::super::element_key(&design_path)
    ));
    let api_row = leaked_debug_selector(format!(
        "desktop-project-recent-{}",
        super::super::element_key(&api_path)
    ));
    let threads_before = workspace.update_in(cx, |workspace, window, cx| {
        workspace.recent_projects = vec![
            DesktopProjectLocation {
                name: "Design".into(),
                path: design_path.clone(),
            },
            DesktopProjectLocation {
                name: "API".into(),
                path: api_path.clone(),
            },
        ];
        workspace
            .sidebar_search
            .update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
        workspace.threads.len()
    });
    cx.run_until_parked();

    for (command, action, query, shown, hidden) in [
        (
            "new project",
            "desktop-command-action-open-project",
            "DESIGN",
            design_row,
            api_row,
        ),
        (
            "new thread",
            "desktop-command-action-new-thread",
            "fixture SERVICE",
            api_row,
            design_row,
        ),
    ] {
        cx.simulate_keystrokes("cmd-k");
        cx.run_until_parked();
        cx.simulate_input(command);
        cx.run_until_parked();
        click_debug_selector(cx, action);
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-project-picker-search");
        assert_rendered_bounds(cx, "desktop-project-local");
        cx.simulate_input(query);
        cx.run_until_parked();
        assert_rendered_bounds(cx, shown);
        assert_no_rendered_bounds(cx, hidden);

        cx.simulate_input(" missing");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-project-picker-no-matches");
        assert_no_rendered_bounds(cx, shown);
        click_debug_selector(cx, "desktop-project-picker-search");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-project-picker-dialog");

        let backdrop = rendered_bounds(cx, "desktop-project-picker-overlay");
        cx.simulate_click(
            backdrop.origin + gpui::point(px(8.), px(8.)),
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "desktop-project-picker-dialog");
        assert_no_rendered_bounds(cx, "desktop-command-bar");
        workspace.update_in(cx, |workspace, window, cx| {
            assert_eq!(workspace.threads.len(), threads_before);
            assert!(workspace.sidebar_search.focus_handle(cx).is_focused(window));
        });
    }

    click_debug_selector(cx, "desktop-sidebar-new-thread");
    cx.run_until_parked();
    cx.simulate_input("bruhs-picker-fixture");
    cx.run_until_parked();
    assert_rendered_bounds(cx, design_row);
    assert_rendered_bounds(cx, api_row);
    cx.simulate_keystrokes("down");
    press_key(cx, "enter");
    assert_no_rendered_bounds(cx, "desktop-project-picker-dialog");
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.threads.len(), threads_before + 1);
        assert_eq!(workspace.active_thread().unwrap().project_path, api_path);
    });
}

#[gpui::test]
fn desktop_palette_child_dialogs_and_servers_return_to_search(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(640.0), px(480.0)));
    cx.simulate_keystrokes("cmd-k");
    cx.run_until_parked();

    for (query, action, back) in [
        (
            "import thread",
            "desktop-command-action-import-thread",
            "desktop-import-back",
        ),
        (
            "move in",
            "desktop-command-action-move-in",
            "desktop-move-in-back",
        ),
        (
            "local server",
            "desktop-command-action-local-servers",
            "desktop-local-servers-back",
        ),
    ] {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .command_input
                .update(cx, |input, cx| input.set_value(query, window, cx));
        });
        cx.run_until_parked();
        click_debug_selector(cx, action);
        cx.run_until_parked();
        assert_rendered_bounds(cx, back);
        assert!(workspace.read_with(cx, |workspace, _| workspace
            .blur_scrim
            .clear_bounds()
            .is_none()));
        match back {
            "desktop-import-back" => cx.simulate_keystrokes("escape"),
            "desktop-move-in-back" => click_debug_selector(cx, back),
            _ => {
                cx.simulate_input("filtered server");
                workspace.update_in(cx, |workspace, window, cx| {
                    workspace.palette_back_focus.focus(window, cx);
                });
                press_key(cx, "enter");
            }
        }
        cx.run_until_parked();
        assert_rendered_bounds(cx, action);
        assert_no_rendered_bounds(cx, back);
        workspace.update_in(cx, |workspace, window, cx| {
            assert_eq!(workspace.command_query(cx), query);
            assert!(workspace.command_input.focus_handle(cx).is_focused(window));
        });
    }

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_local_servers(&OpenLocalServers, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-mode");
    assert_no_rendered_bounds(cx, "desktop-local-servers-back");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-command-bar");
}
