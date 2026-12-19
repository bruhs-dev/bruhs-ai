use super::*;

#[gpui::test]
fn desktop_status_bar_actions_should_match_web_flow(cx: &mut gpui::TestAppContext) {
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
        workspace.set_current_model("gpt-5.5", cx);
        workspace.set_permission_mode(PermissionMode::Default, cx);
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-status-bar");
    assert_rendered_bounds(cx, "desktop-model-status");
    assert_rendered_bounds(cx, "desktop-composer-dictate");
    assert_no_rendered_bounds(cx, "desktop-composer-options");
    assert_provider_logo_bounds(cx, "desktop-chat-provider-logo-codex");

    assert_no_rendered_bounds(cx, "desktop-permission-mode");
    click_debug_selector(cx, "desktop-model-status");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "model-options-footer");
    click_debug_selector(cx, "desktop-model-picker-mode-plan");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.permission_mode, PermissionMode::Plan)
    });
    click_debug_selector(cx, "desktop-permission-mode");
    cx.run_until_parked();
    click_debug_selector(
        cx,
        leaked_debug_selector(format!(
            "desktop-permission-mode-option-{}",
            PermissionMode::BypassPermissions.as_str()
        )),
    );
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.permission_mode, PermissionMode::Plan)
    });
    click_debug_selector(cx, "desktop-model-picker-mode-build");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.permission_mode, PermissionMode::BypassPermissions)
    });
    assert_rendered_bounds(cx, "desktop-composer-status");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-model-picker");

    click_debug_selector(cx, "desktop-model-status");
    cx.run_until_parked();

    // The model chip opens the model picker, not Settings.
    assert_rendered_bounds(cx, "desktop-model-picker");
    assert_no_rendered_bounds(cx, "desktop-settings-dialog");
    let target: &'static str = workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.settings_visible());
        super::super::MODEL_CATALOG
            .iter()
            .map(|model| model.id)
            .find(|id| *id != workspace.current_model)
            .expect("a second model to pick")
    });
    click_debug_selector(
        cx,
        leaked_debug_selector(format!(
            "desktop-model-picker-tab-{}",
            bruhs_models::agent::AgentProvider::for_model(target)
        )),
    );
    cx.run_until_parked();
    click_debug_selector(
        cx,
        leaked_debug_selector(format!(
            "desktop-model-picker-option-{}",
            super::super::element_key(target)
        )),
    );
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        let active_chat = workspace
            .active_thread()
            .expect("status bar test has an active thread")
            .chat
            .read(cx);
        assert_eq!(active_chat.model_id, target);
        assert!(active_chat.model_picker_open);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-model-picker");

    click_debug_selector(cx, "desktop-composer-input");
    cx.simulate_input("/set");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-slash-command-row-settings");
    click_debug_selector(cx, "desktop-slash-command-row-settings");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.settings_visible());
    });
}

#[gpui::test]
fn desktop_chat_header_tasks_toggle_should_match_web_flow(cx: &mut gpui::TestAppContext) {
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
    cx.simulate_resize(gpui::size(gpui::px(1180.0), gpui::px(760.0)));

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = false;
        workspace.set_tasks_panel_visible(false, cx);
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-thread-details-toggle");
    assert_rendered_bounds(cx, "desktop-chat-terminal-toggle");
    assert_rendered_bounds(cx, "desktop-chat-panel-toggle");
    let drag = rendered_bounds(cx, "desktop-chat-drag-area");
    assert!(drag.size.width > gpui::px(0.0));
    assert!(rendered_bounds(cx, "desktop-chat-header-rename-button").right() <= drag.left());
    assert!(drag.right() <= rendered_bounds(cx, "desktop-thread-details-toggle").left());
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(!workspace.tasks_panel_visible);
        let active_chat = workspace
            .active_thread()
            .expect("workspace should have an active thread")
            .chat
            .read(cx);
        assert!(!active_chat.tasks_panel_visible);
    });

    if cx.debug_bounds("thread-details-card").is_none() {
        click_debug_selector(cx, "desktop-thread-details-toggle");
        cx.run_until_parked();
    }
    assert_no_rendered_bounds(cx, "detail-tasks");
    click_debug_selector(cx, "detail-activity");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-tasks");
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-background-tasks-panel");
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.tasks_panel_visible);
        let active_chat = workspace
            .active_thread()
            .expect("workspace should have an active thread")
            .chat
            .read(cx);
        assert!(active_chat.tasks_panel_visible);
    });

    if cx.debug_bounds("thread-details-card").is_none() {
        click_debug_selector(cx, "desktop-thread-details-toggle");
        cx.run_until_parked();
    }
    click_debug_selector(cx, "detail-tasks");
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(!workspace.tasks_panel_visible);
        let active_chat = workspace
            .active_thread()
            .expect("workspace should have an active thread")
            .chat
            .read(cx);
        assert!(!active_chat.tasks_panel_visible);
    });
}

#[gpui::test]
fn desktop_tasks_panel_expand_dismiss_and_close_should_match_web_flow(
    cx: &mut gpui::TestAppContext,
) {
    let app = cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        let app = state.app.clone();
        cx.set_global(state);
        app
    });
    let running_task = app.registry().register(
        "thread-1",
        TaskKind::Shell,
        "Running command",
        serde_json::json!({}),
    );
    app.registry()
        .append_log(&running_task.id, "running output\nstill going");
    let recent_task = app.registry().register(
        "thread-1",
        TaskKind::Shell,
        "Completed command",
        serde_json::json!({}),
    );
    app.registry()
        .append_log(&recent_task.id, "finished output\nexit 0");
    app.registry()
        .update(&recent_task.id, TaskUpdate::exited(200_000, 0));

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
    cx.simulate_resize(gpui::size(gpui::px(1180.0), gpui::px(760.0)));
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = false;
        workspace.tasks_panel_visible = true;
        cx.notify();
    });
    cx.run_until_parked();

    let running_row = background_task_expand_debug_selector(&running_task.id);
    let recent_row = background_task_expand_debug_selector(&recent_task.id);
    let running_log = background_task_log_debug_selector(&running_task.id);
    let recent_log = background_task_log_debug_selector(&recent_task.id);
    assert_rendered_bounds(cx, "desktop-background-tasks-panel");
    assert_rendered_bounds(cx, running_row);
    assert_rendered_bounds(cx, recent_row);
    assert_no_rendered_bounds(cx, running_log);
    assert_no_rendered_bounds(cx, recent_log);

    click_debug_selector(cx, running_row);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(
            workspace.tasks_panel.read(cx).expanded_task_id_for_test(),
            Some(running_task.id.as_str())
        );
    });
    assert_rendered_bounds(cx, running_log);

    click_debug_selector(cx, recent_row);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(
            workspace.tasks_panel.read(cx).expanded_task_id_for_test(),
            Some(recent_task.id.as_str())
        );
    });
    assert_rendered_bounds(cx, recent_log);

    hover_debug_selector(cx, background_task_row_debug_selector(&recent_task.id));
    cx.run_until_parked();
    click_debug_selector(cx, background_task_dismiss_debug_selector(&recent_task.id));
    cx.run_until_parked();
    assert!(app.registry().get(&recent_task.id).is_none());
    workspace.update_in(cx, |workspace, _window, cx| {
        let tasks_panel = workspace.tasks_panel.read(cx);
        assert_eq!(tasks_panel.expanded_task_id_for_test(), None);
        assert!(!tasks_panel.has_task_for_test(&recent_task.id));
    });

    click_debug_selector(cx, "desktop-panel-close");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(!workspace.tasks_panel_visible);
    });
}

#[gpui::test]
fn desktop_sidebar_footer_nav_should_switch_views_like_web(cx: &mut gpui::TestAppContext) {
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

    // Single-row sidebar footer dock: Apps popover trigger + Usage + Settings.
    assert_rendered_bounds(cx, "desktop-sidebar-toggle");
    assert_rendered_bounds(cx, "desktop-sidebar-footer");
    for selector in [
        "desktop-sidebar-apps-trigger",
        "desktop-sidebar-nav-usage",
        "desktop-sidebar-nav-settings",
    ] {
        assert_rendered_bounds(cx, selector);
    }

    let open_app = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        click_debug_selector(cx, "desktop-sidebar-apps-trigger");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-sidebar-apps-menu");
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "desktop-sidebar-apps-menu");
    };

    open_app(cx, "desktop-sidebar-nav-agenda");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Calendar);
    });
    assert_rendered_bounds(cx, "desktop-calendar-page");

    open_app(cx, "desktop-sidebar-nav-tasks");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Tasks);
    });
    // The thread sidebar stays on every view, like the web.
    assert_rendered_bounds(cx, "desktop-workspace-sidebar");

    for (selector, primary, secondary) in [
        (
            "desktop-sidebar-nav-agenda",
            AppView::Calendar,
            AppView::Meetings,
        ),
        (
            "desktop-sidebar-nav-knowledge",
            AppView::Knowledge,
            AppView::Whiteboards { board_id: None },
        ),
        (
            "desktop-sidebar-nav-workbench",
            AppView::Workbench,
            AppView::Terminal,
        ),
    ] {
        open_app(cx, selector);
        click_debug_selector(cx, "desktop-sidebar-secondary-tab");
        cx.run_until_parked();
        workspace.update_in(cx, |workspace, _window, _cx| {
            assert_eq!(workspace.active_view.app_destination(), secondary);
        });
        click_debug_selector(cx, "desktop-sidebar-primary-tab");
        cx.run_until_parked();
        workspace.update_in(cx, |workspace, _window, _cx| {
            assert_eq!(workspace.active_view.app_destination(), primary);
        });
    }
    open_app(cx, "desktop-sidebar-nav-people");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::People);
    });
    click_debug_selector(cx, "desktop-sidebar-nav-settings");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.settings_visible());
        workspace.close_transient_surfaces();
        cx.notify();
    });
    cx.run_until_parked();

    // The sidebar toggle stays in the top bar; the bar has no Threads tab.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_sidebar_for_window(window, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-workspace-sidebar");
    assert_rendered_bounds(cx, "desktop-collapsed-sidebar-strip");
    click_debug_selector(cx, "desktop-sidebar-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-workspace-sidebar");
    assert_rendered_bounds(cx, "desktop-collapsed-sidebar-strip");
    assert_no_rendered_bounds(cx, "desktop-workspace-threads");
    assert_no_rendered_bounds(cx, "desktop-workspace-mode-code");

    // shadcn `SidebarTrigger`: a 28 px ghost button around a 16 px icon.
    let toggle = rendered_bounds(cx, "desktop-sidebar-toggle");
    assert_eq!(
        (f32::from(toggle.size.width), f32::from(toggle.size.height)),
        (28.0, 28.0)
    );
    // One key press toggles once (the click above left focus on it).
    for shown in [false, true] {
        press_key(cx, "enter");
        workspace.update_in(cx, |workspace, _window, _cx| {
            assert_eq!(workspace.sidebar_visible, shown, "Enter toggles once");
        });
    }
}

/// The sidebar footer is a single-row dock: a labeled `Apps` switcher pill on
/// the left and compact utility controls (`Usage`, optional update check, and
/// `Settings`) on the right. The flat list and trigger both show workflow updates.
#[gpui::test]
fn desktop_sidebar_footer_single_row_dock_and_apps_popover(cx: &mut gpui::TestAppContext) {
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
    cx.run_until_parked();

    let footer = rendered_bounds(cx, "desktop-sidebar-footer");
    let trigger = rendered_bounds(cx, "desktop-sidebar-apps-trigger");
    let usage = rendered_bounds(cx, "desktop-sidebar-nav-usage");
    let settings = rendered_bounds(cx, "desktop-sidebar-nav-settings");

    // All dock controls sit on a single horizontal row (32px controls inside 8px vertical padding + 1px border).
    assert_eq!(f32::from(trigger.size.height), theme::CONTROL_PX);
    assert_eq!(
        (f32::from(usage.size.width), f32::from(usage.size.height)),
        (theme::CONTROL_PX, theme::CONTROL_PX)
    );
    assert_eq!(
        (
            f32::from(settings.size.width),
            f32::from(settings.size.height)
        ),
        (theme::CONTROL_PX, theme::CONTROL_PX)
    );
    assert_eq!(trigger.top(), usage.top());
    assert_eq!(trigger.top(), settings.top());
    assert_no_rendered_bounds(cx, "desktop-sidebar-check-updates");
    assert!(
        f32::from(footer.size.height) <= 52.0,
        "footer should remain a single compact row, got {}px",
        f32::from(footer.size.height)
    );
    assert_eq!(trigger.left(), footer.left() + px(8.0));
    assert_eq!(settings.right(), footer.right() - px(8.0));
    assert_no_rendered_bounds(cx, "desktop-sidebar-apps-menu");
    assert_no_rendered_bounds(cx, "desktop-sidebar-apps-unread-badge");

    // Unread Agent workflows count surfaces directly on the Apps trigger even while closed.
    workspace.update_in(cx, |workspace, _window, cx| {
        let unread = |id: &str| bruhs_models::reactive::OutboxItem {
            id: id.into(),
            agent_id: "agent-1".into(),
            run_id: "run-1".into(),
            kind: bruhs_models::reactive::OutboxKind::Notify,
            title: "Water bill paid".into(),
            message: String::new(),
            created_at: EpochMs::UNIX_EPOCH,
            read_at: None,
            resolved_at: None,
            answer: None,
            system: Default::default(),
            approval: None,
        };
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(
                bruhs_models::reactive::ReactiveSnapshot {
                    outbox: vec![unread("update-1"), unread("update-2"), unread("update-3")],
                    ..Default::default()
                },
                cx,
            );
        });
        cx.notify();
    });
    cx.run_until_parked();
    let trigger_badge = rendered_bounds(cx, "desktop-sidebar-apps-unread-badge");
    assert_eq!(f32::from(trigger_badge.size.height), 16.0);

    // Opening the Apps popover floats above the footer with all app destinations and the unread badge.
    click_debug_selector(cx, "desktop-sidebar-apps-trigger");
    cx.run_until_parked();
    let menu = rendered_bounds(cx, "desktop-sidebar-apps-menu");
    assert!(
        menu.bottom() <= trigger.top(),
        "Apps popover should open above the footer trigger"
    );
    let rows = [
        "desktop-sidebar-nav-chat",
        "desktop-sidebar-nav-inbox",
        "desktop-sidebar-nav-tasks",
        "desktop-sidebar-nav-agenda",
        "desktop-sidebar-nav-knowledge",
        "desktop-sidebar-nav-people",
        "desktop-sidebar-nav-life",
        "desktop-sidebar-nav-agents",
        "desktop-sidebar-nav-workbench",
    ]
    .map(|selector| rendered_bounds(cx, selector));
    assert_eq!(
        rows.len(),
        super::super::sidebar_ui::SIDEBAR_APPS_ITEM_COUNT
    );
    assert_eq!(rows[0].top() - menu.top(), px(7.0));
    for pair in rows.windows(2) {
        assert_eq!(pair[1].top() - pair[0].bottom(), px(1.0));
    }
    assert_eq!(menu.bottom() - rows.last().unwrap().bottom(), px(7.0));
    assert_rendered_bounds(cx, "desktop-sidebar-agent-workflows-badge");

    // Escape closes the popover cleanly without leaving it open.
    press_key(cx, "escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-sidebar-apps-menu");

    // Open Workflows from Agents, then verify the popup focuses its parent app.
    click_debug_selector(cx, "desktop-sidebar-apps-trigger");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-nav-agents");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-secondary-tab");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-sidebar-apps-menu");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Automations);
    });
    click_debug_selector(cx, "desktop-sidebar-apps-trigger");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, _cx| {
        assert!(workspace.sidebar_apps_items[7].is_focused(window));
    });
    press_key(cx, "down");
    press_key(cx, "down");
    press_key(cx, "enter");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Chat);
    });
}

/// Like the web, each capture destination shows its icon above its label.
#[gpui::test]
fn desktop_capture_kinds_should_show_their_icons_above_the_labels(cx: &mut gpui::TestAppContext) {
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
        workspace.open_capture_dialog(&super::super::OpenCapture, window, cx);
    });
    cx.run_until_parked();
    for kind in bruhs_models::CaptureKind::ALL {
        let name = kind.label().to_lowercase();
        let tab = rendered_bounds(
            cx,
            leaked_debug_selector(format!("desktop-capture-kind-{name}")),
        );
        let icon = rendered_bounds(
            cx,
            leaked_debug_selector(format!("desktop-capture-kind-{name}-icon")),
        );
        assert_eq!(f32::from(icon.size.width), theme::ICON_INLINE_PX, "{name}");
        assert!(
            (icon.center().x - tab.center().x).abs() < px(1.0),
            "{name}'s icon is centered"
        );
        assert!(
            icon.center().y < tab.center().y,
            "{name}'s icon sits above its label"
        );
    }
}

#[gpui::test]
fn desktop_today_plan_review_apply_and_undo_should_be_one_transaction(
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
    let clock = bruhs_time::DateTime::new(2026, 11, 13, 8, 0, 0)
        .expect("a valid date")
        .in_local()
        .single()
        .unwrap();
    let now = EpochMs::saturating_from_i64(clock.as_millis());
    let now_ms = now.as_f64();

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Calendar;
        workspace.day_plan_test_now = Some(clock);
        workspace.calendar_events.clear();
        workspace.work_items = vec![DesktopWorkItem {
            source: None,
            id: "today-task".to_string(),
            project_id: None,
            title: "Protect focus".to_string(),
            description: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: None,
            planning: WorkItemPlanning::default(),
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        workspace.day_plan_proposal = Some(bruhs_models::DayPlanProposal {
            id: "proposal".to_string(),
            created_at_ms: now.as_millis(),
            blocks: vec![bruhs_models::ProposedTimeBlock {
                id: "today-block".to_string(),
                task_id: "today-task".to_string(),
                task_title: "Protect focus".to_string(),
                start_at_ms: now_ms + 3_600_000.0,
                end_at_ms: now_ms + 6_300_000.0,
            }],
            unscheduled_count: 0,
            unscheduled_task_ids: Vec::new(),
            busy_blocks_respected: 0,
        });
        cx.notify();
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-day-plan-apply");
    click_debug_selector(cx, "desktop-day-plan-apply");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.day_plan_proposal.is_none());
        let encoded = serde_json::to_vec(&workspace.snapshot(cx)).unwrap();
        let restored: PersistedWorkspaceState = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            restored.day_plan_undo.as_ref().unwrap().ownership,
            workspace.day_plan_undo.as_ref().unwrap().ownership
        );
        assert_eq!(restored.calendar_events.len(), 1);
        assert_eq!(workspace.calendar_events.len(), 1);
        assert_eq!(
            workspace.work_items[0].planning.time_block_event_ids,
            ["today-block"]
        );
        let task = &mut workspace.work_items[0];
        task.title = "Newer owner title".into();
        task.description = Some("Keep the newer description".into());
        task.status = DesktopWorkItemStatus::Done;
        task.planning.estimate_minutes = Some(120);
        task.planning
            .time_block_event_ids
            .push("manual-block".into());
    });

    assert_rendered_bounds(cx, "desktop-day-plan-undo");
    click_debug_selector(cx, "desktop-day-plan-undo");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.calendar_events.is_empty());
        assert_eq!(workspace.work_items[0].title, "Newer owner title");
        assert_eq!(workspace.work_items[0].status, DesktopWorkItemStatus::Done);
        assert_eq!(workspace.work_items[0].planning.estimate_minutes, Some(120));
        assert_eq!(
            workspace.work_items[0].planning.time_block_event_ids,
            ["manual-block"]
        );
        assert!(workspace.day_plan_undo.is_none());
    });
    for kind in ["deleted", "completed", "conflict"] {
        workspace.update_in(cx, |workspace, _window, cx| {
            workspace.work_items[0].title = "Protect focus".into();
            workspace.work_items[0].status = DesktopWorkItemStatus::Todo;
            workspace.work_items[0].planning = WorkItemPlanning::default();
            workspace.calendar_events.clear();
            workspace.draft_desktop_day_plan(cx);
            let block = workspace.day_plan_proposal.as_ref().unwrap().blocks[0].clone();
            match kind {
                "deleted" => workspace.work_items.clear(),
                "completed" => workspace.work_items[0].status = DesktopWorkItemStatus::Done,
                _ => workspace.calendar_events.push(DesktopCalendarEvent {
                    id: "new-independent-commitment".into(),
                    title: "New commitment".into(),
                    start_at: super::super::local_datetime_from_ms(block.start_at_ms).unwrap(),
                    end_at: super::super::local_datetime_from_ms(block.end_at_ms).unwrap(),
                    all_day: false,
                    color: None,
                    notes: None,
                    ..Default::default()
                }),
            }
            let before_tasks = workspace.planning_work_items();
            let before_events = workspace.planning_calendar_events(cx);
            workspace.apply_desktop_day_plan(cx);
            assert_eq!(workspace.planning_work_items(), before_tasks);
            assert_eq!(workspace.planning_calendar_events(cx), before_events);
            assert!(workspace.day_plan_error.is_some());
            assert!(workspace.day_plan_undo.is_none());
            if workspace.work_items.is_empty() {
                workspace.work_items.push(DesktopWorkItem {
                    source: None,
                    id: "today-task".into(),
                    project_id: None,
                    title: "Protect focus".into(),
                    description: None,
                    status: DesktopWorkItemStatus::Todo,
                    priority: DesktopPriority::High,
                    due_date: None,
                    planning: WorkItemPlanning::default(),
                    updated_at: now,
                });
            }
        });
    }
}
