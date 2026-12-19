use super::*;

#[gpui::test]
fn desktop_settings_modal_focus_should_stay_trapped_like_web_dialog(cx: &mut gpui::TestAppContext) {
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

    set_model_for_visual_test(
        &workspace,
        cx,
        "claude-sonnet-4-6",
        TestAuthState::Unauthenticated,
    );
    cx.run_until_parked();
    assert_provider_logo_bounds(cx, "desktop-chat-provider-logo-claude");
    assert_rendered_bounds(cx, "desktop-auth-banner");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.settings_visible());
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
    cx.simulate_keystrokes("tab tab tab tab tab shift-tab shift-tab shift-tab");

    workspace.update_in(cx, |workspace, window, cx| {
        assert!(workspace.settings_visible());
        assert!(workspace
            .modal_start_focus_handle
            .contains_focused(window, cx));
    });
}

#[gpui::test]
fn desktop_codex_model_should_not_render_claude_auth_banner_like_web(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });

    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        workspace.update(cx, |workspace, cx| {
            workspace.current_model = "gpt-5.5".to_string();
            let chats = workspace
                .threads
                .iter()
                .map(|thread| thread.chat.clone())
                .collect::<Vec<_>>();
            for chat in chats {
                chat.update(cx, |chat, cx| {
                    chat.set_model("gpt-5.5", cx);
                });
            }
            cx.notify();
        });
        bruhs_ui::Root::new(workspace, window, cx)
    });

    assert_provider_logo_bounds(cx, "desktop-chat-provider-logo-codex");
    assert_no_rendered_bounds(cx, "desktop-auth-banner");
}

#[test]
fn persisted_thread_without_card_fields_should_still_load() {
    let legacy = r#"{"id":"t1","title":"Old","project_name":"p","project_path":"/p","updated_at":"now","model_id":"gpt-5.4","permission_mode":"default","messages":[]}"#;
    let thread: PersistedThread = serde_json::from_str(legacy).expect("legacy record loads");
    assert_eq!(thread.updated_at_ms, EpochMs::UNIX_EPOCH);
    assert!(!thread.pinned);
    assert!(!thread.settled);
    assert_eq!(thread.branch, None);
    assert_eq!(thread.worktree_path, None);
    assert_eq!(thread.effort, None);
    assert!(!thread.run_locked);
    let state: PersistedWorkspaceState = serde_json::from_str("{}").expect("empty state loads");
    assert_eq!(state.sidebar_settled_open, None);
    assert_eq!(state.run_choice, "");
    assert_eq!(state.claude_effort, None);
    assert_eq!(state.previous_worktree, None);
    assert_eq!(thread_link("abc"), "bruhs://thread/abc");
}

#[gpui::test]
fn desktop_settings_sections_switch_and_dropdowns_select(cx: &mut gpui::TestAppContext) {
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
        workspace.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-nav-notifications");
    assert_no_rendered_bounds(cx, "desktop-settings-nav-threads");
    click_debug_selector(cx, "desktop-settings-nav-projects");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-project-start-folder");
    assert_no_rendered_bounds(cx, "desktop-settings-row-model");
    assert_no_rendered_bounds(cx, "desktop-settings-row-access-mode");

    // A pointer can only select a tab inside the independently scrolling sidebar.
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.settings_nav_scroll.set_offset(gpui::point(
            px(0.),
            -workspace.settings_nav_scroll.max_offset().y,
        ));
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-settings-nav-meetings");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-transcription-provider");
    cx.run_until_parked();
    click_debug_selector(
        cx,
        "desktop-transcription-provider-option-open_ai_compatible",
    );
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-transcription-server-model");
    assert_no_rendered_bounds(cx, "desktop-settings-row-whisper-model");
    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .settings_transcription_model_input
            .update(cx, |input, cx| {
                input.replace_all("synthetic-model", window, cx);
            });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        let prefs = &workspace.meetings_hub.read(cx).prefs;
        assert_eq!(
            prefs.transcription.provider,
            bruhs_models::TranscriptionProvider::OpenAiCompatible
        );
        assert_eq!(prefs.transcription.remote_model, "synthetic-model");
        let body =
            crate::views::meetings_hub::capture_start_body(prefs, "synthetic-recording", 1.0)
                .unwrap();
        assert_eq!(body.transcription, Some(prefs.transcription.clone()));
        let restored: crate::views::meetings_hub::MeetingPrefs =
            serde_json::from_str(&serde_json::to_string(prefs).unwrap()).unwrap();
        assert_eq!(restored, *prefs);
    });
    click_debug_selector(cx, "desktop-transcription-provider");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-transcription-provider-option-local_whisper");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-whisper-model");
    assert_no_rendered_bounds(cx, "desktop-settings-row-transcription-server-model");
    assert_rendered_bounds(cx, "desktop-settings-row-live-whisper-model");
    workspace.update_in(cx, |workspace, _window, cx| {
        let prefs = &workspace.meetings_hub.read(cx).prefs;
        assert_eq!(prefs.transcription.remote_model, "synthetic-model");
    });

    workspace.update_in(cx, |workspace, _, cx| {
        workspace
            .settings_nav_scroll
            .set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-settings-nav-keyboard");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-keybinding-row-0");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.settings_scroll.offset().y, px(0.0));
        assert_eq!(
            workspace.settings_section,
            super::super::SettingsSection::Keyboard
        );
    });
    workspace.update_in(cx, |w, _, cx| {
        w.settings_nav_scroll
            .set_offset(gpui::point(px(0.), px(-10_000.)));
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-settings-nav-about");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-about-version");
    // The spy reads the post-jump layout on the following frame (the
    // app requests it; the test harness needs a nudge).
    workspace.update_in(cx, |_workspace, _window, cx| cx.notify());
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.settings_section,
            super::super::SettingsSection::About
        );
    });
}

#[test]
fn settings_section_ids_are_stable() {
    let ids: Vec<&str> = super::super::SettingsSection::ALL
        .iter()
        .map(|s| s.id())
        .collect();
    assert_eq!(
        ids,
        [
            "notifications",
            "appearance",
            "keyboard",
            "voice",
            "updates",
            "browser",
            "devices",
            "scheduled-tasks",
            "projects",
            "source-control",
            "worktrees",
            "inbox",
            "connections",
            "access",
            "vault",
            "apps",
            "meetings",
            "maintenance",
            "backup",
            "diagnostics",
            "labs",
            "about",
            "archived"
        ]
    );
}

#[test]
fn palette_helpers_match_thread_links_queries_and_browser_command() {
    assert_eq!(
        super::super::thread_link_id("bruhs://thread/abc-1"),
        Some("abc-1")
    );
    assert_eq!(
        super::super::thread_link_id("  bruhs://thread/abc/ "),
        Some("abc")
    );
    assert_eq!(super::super::thread_link_id("bruhs://thread/"), None);
    assert_eq!(super::super::thread_link_id("open project"), None);
    assert!(super::super::text_matches_query(
        "Fix the Parser bug",
        "parser fix"
    ));
    assert!(!super::super::text_matches_query("Fix the parser", "lexer"));
    assert!(super::super::text_matches_query("anything", ""));
    assert_eq!(
        super::super::browser_open_command("http://localhost:3000").1,
        vec!["http://localhost:3000"]
    );
}

#[gpui::test]
fn desktop_palette_threads_mode_and_thread_links(cx: &mut gpui::TestAppContext) {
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

    let (parser_id, other_id) = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project(
            "proj".to_string(),
            "/tmp/bruhs-desktop-palette-test".to_string(),
            window,
            cx,
        );
        let parser_id = workspace.active_thread_id.clone().expect("thread");
        workspace
            .active_thread()
            .expect("thread")
            .chat
            .update(cx, |chat, _cx| {
                chat.thread_title = "Fix the parser".to_string()
            });
        workspace.new_thread_in_project(
            "proj".to_string(),
            "/tmp/bruhs-desktop-palette-test".to_string(),
            window,
            cx,
        );
        let other_id = workspace.active_thread_id.clone().expect("thread");
        workspace
            .active_thread()
            .expect("thread")
            .chat
            .update(cx, |chat, _cx| {
                chat.thread_title = "Calendar sync".to_string()
            });
        // Like the web, threads show up in the command bar once a query
        // is typed (⌘⇧F opens the transcript Search page instead).
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
        (parser_id, other_id)
    });
    cx.run_until_parked();
    let parser_row = leaked_debug_selector(format!(
        "desktop-command-thread-{}",
        super::super::element_key(&parser_id)
    ));
    let other_row = leaked_debug_selector(format!(
        "desktop-command-thread-{}",
        super::super::element_key(&other_id)
    ));
    assert_no_rendered_bounds(cx, parser_row);
    assert_no_rendered_bounds(cx, other_row);

    cx.simulate_input("parser");
    cx.run_until_parked();
    assert_rendered_bounds(cx, parser_row);
    assert_no_rendered_bounds(cx, other_row);
    click_debug_selector(cx, parser_row);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.active_thread_id.as_deref(),
            Some(parser_id.as_str())
        );
        assert!(!workspace.command_bar_visible());
    });

    // A pasted thread reference resolves to that one thread in any mode.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.focus_command_bar(&FocusCommandBar, window, cx);
        let link = thread_link(&other_id);
        workspace
            .command_input
            .update(cx, |input, cx| input.set_value(link, window, cx));
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, other_row);
    assert_no_rendered_bounds(cx, parser_row);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.execute_first_command(window, cx);
        assert_eq!(
            workspace.active_thread_id.as_deref(),
            Some(other_id.as_str())
        );
    });

    // ⌘⇧J: servers mode shows its chip and empty state under test.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_local_servers(&OpenLocalServers, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-mode");
    assert_rendered_bounds(cx, "desktop-command-empty");
}

#[gpui::test]
fn desktop_terminal_drawer_and_view_should_render_like_web(cx: &mut gpui::TestAppContext) {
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
    cx.simulate_resize(gpui::size(px(1100.), px(850.)));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-terminal-drawer");
    let composer_closed = rendered_bounds(cx, "desktop-composer");

    // ⌘J: the drawer under the chat, with the empty state (no shell is
    // spawned under test).
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_terminal(&ToggleTerminal, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-terminal-drawer");
    assert_rendered_bounds(cx, "desktop-terminal-empty");
    assert_rendered_bounds(cx, "desktop-terminal-empty-home");
    assert_rendered_bounds(cx, "desktop-terminal-close-drawer");
    let new = rendered_bounds(cx, "desktop-terminal-new");
    let dock = rendered_bounds(cx, "desktop-terminal-move-dock");
    let close = rendered_bounds(cx, "desktop-terminal-close-drawer");
    assert_eq!(new.center().y, dock.center().y);
    assert_eq!(dock.center().y, close.center().y);
    assert_eq!(dock.left() - new.right(), close.left() - dock.right());
    let drawer = rendered_bounds(cx, "desktop-terminal-drawer");
    assert_eq!(
        drawer.size.height,
        px(crate::views::terminal_panel::TERMINAL_DRAWER_HEIGHT_PX)
    );
    let composer_open = rendered_bounds(cx, "desktop-composer");
    let shift = composer_closed.center().y - composer_open.center().y;
    assert!((shift - drawer.size.height / 2.).abs() <= px(2.));
    assert!(composer_open.bottom() < drawer.top());

    click_debug_selector(cx, "desktop-terminal-move-dock");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-terminal-side");
    assert_no_rendered_bounds(cx, "desktop-terminal-drawer");
    click_debug_selector(cx, "desktop-terminal-move-dock");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-terminal-drawer");
    assert_no_rendered_bounds(cx, "desktop-terminal-side");

    // ⌘J again hides it.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_terminal(&ToggleTerminal, window, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-terminal-drawer");
    assert_eq!(rendered_bounds(cx, "desktop-composer"), composer_closed);

    // The Terminal view hosts the same panel at full height.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_terminal_view(&OpenTerminalView, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-terminal-page");
    assert_rendered_bounds(cx, "desktop-terminal-page-header");
    // The shared page header is one bar, not a column whose text wrapped
    // a glyph per line and pushed the terminal off the page.
    assert!(
        rendered_bounds(cx, "desktop-terminal-page-header")
            .size
            .height
            < gpui::px(96.0)
    );
    assert_rendered_bounds(cx, "desktop-terminal-empty");
    assert_no_rendered_bounds(cx, "desktop-terminal-close-drawer");

    // A session renders its grid, cursor, tab and status.
    let panel = workspace.update(cx, |workspace, _| workspace.terminal_panel.clone());
    let info = bruhs_core::terminal::TerminalInfo {
        id: "sess-1".into(),
        cwd: Some("/tmp/proj".into()),
        title: "proj".into(),
        project_name: Some("proj".into()),
        cols: 80,
        rows: 24,
        created_at_ms: 1,
    };
    let view = panel.update(cx, |panel, cx| panel.push_detached(info, cx));
    view.update(cx, |view, cx| view.feed(b"hello \x1b[32mgreen\x1b[0m", cx));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-terminal-empty");
    assert_rendered_bounds(cx, "desktop-terminal-view");
    assert_rendered_bounds(cx, "desktop-terminal-cursor");
    assert_rendered_bounds(cx, "desktop-terminal-status");
    let key = super::super::element_key("sess-1");
    let tab_selector = leaked_debug_selector(format!("desktop-terminal-tab-{key}"));
    assert_rendered_bounds(cx, tab_selector);
    panel.update(cx, |panel, _| assert_eq!(panel.active_id(), Some("sess-1")));
    view.update(cx, |view, cx| {
        let (rows, cursor) = view.snapshot(cx);
        assert_eq!(rows[0].text, "hello green");
        assert_eq!(cursor.map(|c| (c.row, c.col)), Some((0, 11)));
        assert!(view.selection_text().is_none());
        // The canvas prepaint measured the page and resized the grid
        // away from the 80×24 it was created with.
        assert_ne!(
            view.size(),
            crate::views::terminal_view::TermSize { cols: 80, rows: 24 },
            "grid should follow the rendered bounds"
        );
        assert!(view.size().cols > 2 && view.size().rows > 1);
    });

    // The folder button opens the project picker directly.
    assert_rendered_bounds(cx, "desktop-terminal-new-folder");
    click_debug_selector(cx, "desktop-terminal-new-folder");
    cx.run_until_parked();
    workspace.update(cx, |workspace, _| {
        assert!(workspace.project_picker_visible());
        assert!(workspace.project_picker_for_terminal());
    });
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.close_overlays(&CloseOverlays, window, cx);
        assert!(!workspace.project_picker_for_terminal());
    });
    cx.run_until_parked();

    // Closing the tab from its × brings the empty state back.
    let close_selector = leaked_debug_selector(format!("desktop-terminal-tab-close-{key}"));
    click_debug_selector(cx, close_selector);
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, tab_selector);
    assert_rendered_bounds(cx, "desktop-terminal-empty");
}

#[gpui::test]
fn desktop_preview_surface_should_render_like_web(cx: &mut gpui::TestAppContext) {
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
    assert_no_rendered_bounds(cx, "desktop-preview-panel");

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("panel-test".into(), "/tmp/panel-test".into(), window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-chat-panel-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-panel-launcher");
    assert_no_rendered_bounds(cx, "desktop-panel-tab-tasks");
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-panel-tab-preview");
    assert_rendered_bounds(cx, "desktop-preview-panel");
    assert_rendered_bounds(cx, "desktop-preview-empty");
    assert_rendered_bounds(cx, "desktop-preview-servers");
    assert_rendered_bounds(cx, "desktop-preview-go");

    // A scanned server is one click from a page.
    let panel = workspace.update(cx, |workspace, _| workspace.preview_panel.clone());
    panel.update(cx, |panel, cx| {
        panel.set_servers_for_test(
            vec![bruhs_core::preview::LocalServer {
                port: 3000,
                command: "node".into(),
                pid: 1,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-preview-server-3000");
    click_debug_selector(cx, "desktop-preview-server-3000");
    cx.run_until_parked();
    panel.update(cx, |panel, _| {
        assert_eq!(panel.url(), Some("http://localhost:3000"));
    });
    assert_no_rendered_bounds(cx, "desktop-preview-empty");
    assert_rendered_bounds(cx, "desktop-preview-page");

    // Clear returns to the list; the Diff tab replaces the surface.
    click_debug_selector(cx, "desktop-preview-clear");
    cx.run_until_parked();
    panel.update(cx, |panel, _| assert_eq!(panel.url(), None));
    assert_rendered_bounds(cx, "desktop-preview-empty");
    click_debug_selector(cx, "desktop-panel-add");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-panel-add-option-Diff");
    cx.run_until_parked();
    workspace.update(cx, |workspace, _| {
        assert!(workspace.diff_panel_visible && !workspace.preview_panel_visible);
    });
    assert_no_rendered_bounds(cx, "desktop-preview-panel");

    // Closing the active tool tab returns to the other open tab.
    click_debug_selector(cx, "desktop-panel-tab-diff-close");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-panel-tab-diff");
    assert_rendered_bounds(cx, "desktop-preview-panel");
    click_debug_selector(cx, "desktop-panel-tab-preview-close");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-panel-launcher");
    click_debug_selector(cx, "desktop-panel-close");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-right-panel");
    click_debug_selector(cx, "desktop-chat-panel-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-panel-launcher");
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.toggle_preview(&TogglePreview, window, cx);
        assert!(workspace.preview_panel_visible);
        assert!(!workspace.panel_launcher_visible);
    });
}

#[test]
fn step_thread_index_wraps_both_ways() {
    let order = ["a", "b", "c"];
    assert_eq!(step_thread_index(&order, Some("a"), 1), Some(1));
    assert_eq!(step_thread_index(&order, Some("c"), 1), Some(0));
    assert_eq!(step_thread_index(&order, Some("a"), -1), Some(2));
    assert_eq!(step_thread_index(&order, None, 1), Some(0));
    assert_eq!(step_thread_index(&order, None, -1), Some(2));
    assert_eq!(step_thread_index(&order, Some("zz"), 1), Some(0));
    assert_eq!(step_thread_index(&[], Some("a"), 1), None);
    // Steps longer than the list wrap like `rem_euclid`.
    for delta in -7..=7_isize {
        let len = isize::try_from(order.len()).unwrap();
        assert_eq!(
            step_thread_index(&order, Some("b"), delta),
            usize::try_from((1 + delta).rem_euclid(len)).ok(),
            "delta {delta}"
        );
    }
}

/// Every key bound in `main.rs` shows up in the Settings keymap table.
#[test]
fn desktop_keymap_covers_every_bound_action() {
    fn glyphs(binding: &str) -> String {
        let mut out = String::new();
        let parts: Vec<&str> = binding.split('-').collect();
        let (mods, key) = parts.split_at(parts.len().saturating_sub(1));
        // "cmd-shift-[" splits as ["cmd", "shift", "["]; a lone "-" would not.
        for m in mods {
            out.push_str(match *m {
                "cmd" => "⌘",
                "shift" => "⇧",
                "alt" => "⌥",
                "ctrl" => "⌃",
                other => other,
            });
        }
        let key = key.first().copied().unwrap_or("");
        out.push_str(&match key {
            "escape" => "Esc".to_string(),
            k => k.to_ascii_uppercase(),
        });
        out
    }
    let listed: Vec<&str> = super::super::DESKTOP_KEYMAP
        .iter()
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect();
    for binding in crate::DESKTOP_GLOBAL_SHORTCUTS {
        let glyph = glyphs(binding);
        let is_digit_jump = glyph.starts_with('⌘')
            && glyph.len() == "⌘1".len()
            && glyph.ends_with(|c: char| c.is_ascii_digit());
        let covered = listed.contains(&glyph.as_str())
            || (is_digit_jump && listed.contains(&"⌘1") && listed.contains(&"⌘9"));
        assert!(
            covered,
            "{binding} ({glyph}) is bound but missing from DESKTOP_KEYMAP"
        );
    }
}

#[test]
fn right_panel_toggle_surface_semantics() {
    // Opening Diff hides Tasks; toggling Diff again closes everything.
    assert_eq!(
        right_panel_after_toggle(true, false, false, RightPanelSurface::Diff),
        (false, true, false)
    );
    assert_eq!(
        right_panel_after_toggle(false, true, false, RightPanelSurface::Diff),
        (false, false, false)
    );
    assert_eq!(
        right_panel_after_toggle(false, true, false, RightPanelSurface::Tasks),
        (true, false, false)
    );
    assert_eq!(
        right_panel_after_toggle(true, false, false, RightPanelSurface::Tasks),
        (false, false, false)
    );
    // Preview behaves like the others: it replaces, then toggles off.
    assert_eq!(
        right_panel_after_toggle(false, true, false, RightPanelSurface::Preview),
        (false, false, true)
    );
    assert_eq!(
        right_panel_after_toggle(false, false, true, RightPanelSurface::Preview),
        (false, false, false)
    );
    // The file tab is not one of the three toggles.
    assert_eq!(
        right_panel_after_toggle(false, true, false, RightPanelSurface::File),
        (false, true, false)
    );
    assert_eq!(
        right_panel_after_toggle(true, true, true, RightPanelSurface::Files),
        (false, false, false)
    );
    assert_eq!(
        showing_surface(true, true, true, true, true),
        RightPanelSurface::File
    );
    assert_eq!(
        showing_surface(false, true, true, true, true),
        RightPanelSurface::Pull
    );
    assert_eq!(
        showing_surface(false, false, true, true, true),
        RightPanelSurface::Files
    );
    assert_eq!(
        showing_surface(false, false, false, false, false),
        RightPanelSurface::Tasks
    );
}

#[gpui::test]
fn desktop_diff_panel_renders_files_and_gaps(cx: &mut gpui::TestAppContext) {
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

    const RAW: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n fn main() {\n-    old();\n+    new();\n+    more();\n }\n@@ -12,2 +13,2 @@ fn x()\n a\n b\n";
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project(
            "proj".to_string(),
            "/tmp/bruhs-desktop-diff-test".to_string(),
            window,
            cx,
        );
        workspace.tasks_panel_visible = true;
        workspace.toggle_diff(&ToggleDiff, window, cx);
        assert!(workspace.diff_panel_visible);
        assert!(!workspace.tasks_panel_visible, "one surface at a time");
        assert_eq!(
            workspace.diff_panel.read(cx).project_path(),
            Some("/tmp/bruhs-desktop-diff-test")
        );
        let panel = workspace.diff_panel.clone();
        panel.update(cx, |panel, cx| panel.set_diff_text_for_test(RAW, cx));
        assert_eq!(panel.read(cx).file_count_for_test(), 1);
    });
    cx.run_until_parked();

    let file_key = crate::views::diff_panel::element_key_for_test("src/a.rs");
    assert_rendered_bounds(cx, "desktop-right-panel");
    assert_rendered_bounds(cx, "desktop-panel-tab-diff");
    assert_rendered_bounds(cx, "desktop-diff-panel");
    assert_rendered_bounds(cx, "desktop-diff-stats");
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{file_key}")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-open-{file_key}")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-gap-{file_key}-1")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-body-{file_key}")),
    );

    // Collapse the file: body and gaps go away, header stays.
    click_debug_selector(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{file_key}")),
    );
    cx.run_until_parked();
    assert_no_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-body-{file_key}")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{file_key}")),
    );

    // Per-turn scope: pick a turn from the scope dropdown.
    workspace.update_in(cx, |workspace, _window, cx| {
        let panel = workspace.diff_panel.clone();
        panel.update(cx, |panel, cx| {
            panel.set_turns(
                vec![crate::views::diff_panel::DesktopTurnFiles {
                    label: "Turn: Fix the parser".to_string(),
                    prompt: "Fix the parser".to_string(),
                    files: crate::views::diff_panel::parse_unified(
                        "diff --git a/turn.rs b/turn.rs\n--- a/turn.rs\n+++ b/turn.rs\n@@ -1,1 +1,1 @@\n-old\n+new\n",
                    ),
                }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-diff-scope");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-diff-scope-list");
    click_debug_selector(cx, "desktop-diff-scope-option-turn-0");
    cx.run_until_parked();
    let turn_key = crate::views::diff_panel::element_key_for_test("turn.rs");
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{turn_key}")),
    );
    assert_no_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{file_key}")),
    );
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(
            workspace.diff_panel.read(cx).scope_for_test(),
            crate::views::diff_panel::DiffScope::Turn(0)
        );
    });
    click_debug_selector(cx, "desktop-diff-scope");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-diff-scope-option-working-tree");
    cx.run_until_parked();
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-diff-file-{file_key}")),
    );

    // Tabs switch surfaces; × closes the panel; ⌘⌥B brings the last one back.
    click_debug_selector(cx, "desktop-panel-add");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-panel-add-option-Tasks");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.tasks_panel_visible);
        assert!(!workspace.diff_panel_visible);
    });
    assert_rendered_bounds(cx, "desktop-background-tasks-panel");
    click_debug_selector(cx, "desktop-panel-close");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        assert!(!workspace.right_panel_open());
        workspace.toggle_panel(&TogglePanel, window, cx);
        assert!(workspace.tasks_panel_visible, "reopens the last surface");
        workspace.close_panel(&ClosePanel, window, cx);
        assert!(!workspace.right_panel_open());
    });
    assert_no_rendered_bounds(cx, "desktop-right-panel");
}

#[gpui::test]
fn desktop_code_thread_cards_and_settled_fold_should_match_web_sidebar(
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

    let (fresh_id, settled_id) = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project(
            "proj".to_string(),
            "/tmp/bruhs-desktop-card-test".to_string(),
            window,
            cx,
        );
        workspace.new_thread_in_project(
            "proj".to_string(),
            "/tmp/bruhs-desktop-card-test".to_string(),
            window,
            cx,
        );
        let ids: Vec<String> = workspace
            .threads
            .iter()
            .filter(|thread| thread.project_name == "proj")
            .map(|thread| thread.id.clone())
            .collect();
        let (settled_id, fresh_id) = (ids[0].clone(), ids[1].clone());
        workspace.idle_settle_days = 1;
        for thread in workspace.threads.iter_mut() {
            if thread.id == settled_id {
                thread.branch = Some("main".to_string());
                // The idle rule puts this thread in Settled without a manual flag.
                thread.updated_at_ms = bruhs_models::EpochMs::UNIX_EPOCH;
            } else if thread.id == fresh_id {
                thread.branch = Some("feature/cards".to_string());
            }
        }
        workspace.sidebar_settled_open = false;
        cx.notify();
        (fresh_id, settled_id)
    });
    cx.run_until_parked();

    let fresh_key = super::super::element_key(&fresh_id);
    let settled_key = super::super::element_key(&settled_id);
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-thread-card-project-{fresh_key}")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-thread-card-title-{fresh_key}")),
    );
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-thread-card-branch-{fresh_key}")),
    );
    // The settled thread hides behind the fold until it is opened.
    assert_rendered_bounds(cx, "desktop-sidebar-settled-fold");
    assert_no_rendered_bounds(cx, thread_row_debug_selector(&settled_id));
    click_debug_selector(cx, "desktop-sidebar-settled-fold");
    cx.run_until_parked();
    assert_rendered_bounds(cx, thread_row_debug_selector(&settled_id));
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-thread-card-branch-{settled_key}")),
    );
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.sidebar_settled_open);
    });

    // Pinning clears the settled flag: the card leaves the fold and shows its pin.
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.select_thread_by_id(&settled_id, cx);
        workspace.toggle_pin_active(cx);
        workspace.sidebar_settled_open = false;
        let thread = workspace
            .threads
            .iter()
            .find(|thread| thread.id == settled_id)
            .expect("thread exists");
        assert!(thread.pinned);
        assert!(!thread.settled);
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, thread_row_debug_selector(&settled_id));
    assert_rendered_bounds(
        cx,
        leaked_debug_selector(format!("desktop-thread-pin-{settled_key}")),
    );
    assert_no_rendered_bounds(cx, "desktop-sidebar-settled-fold");

    // Unpin returns the thread to the active shelf.
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(workspace.toggle_pinned_by_id(&settled_id, cx), Some(false));
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, thread_row_debug_selector(&settled_id));
    assert_no_rendered_bounds(cx, "desktop-sidebar-settled-fold");
}
