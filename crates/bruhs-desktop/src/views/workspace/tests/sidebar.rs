use super::*;

#[gpui::test]
fn desktop_workspace_sidebar_controls_and_cards_should_match_web_flow(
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

    let mut general_id = String::new();
    let mut code_id = String::new();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.active_view = AppView::Chat;
        workspace.sidebar_visible = true;
        workspace.threads.clear();
        let general = Workspace::create_thread_with_title(
            String::new(),
            String::new(),
            workspace.current_model.clone(),
            workspace.permission_mode,
            "General chat",
            window,
            cx,
        );
        general_id = general.id.clone();
        let code = Workspace::create_thread_with_title(
            "Alpha".to_string(),
            "/tmp/alpha".to_string(),
            workspace.current_model.clone(),
            workspace.permission_mode,
            "Alpha session",
            window,
            cx,
        );
        code_id = code.id.clone();
        workspace.active_thread_id = Some(general_id.clone());
        workspace.threads = vec![general, code];
        cx.notify();
    });
    cx.run_until_parked();

    assert_rendered_bounds(cx, "desktop-workspace-sidebar");
    assert_rendered_bounds(cx, "desktop-sidebar-header");
    assert_rendered_bounds(cx, "desktop-sidebar-search");
    assert_rendered_bounds(cx, "desktop-sidebar-new-thread");
    assert_rendered_bounds(cx, "desktop-workspace-navigation");
    let brand = rendered_bounds(cx, "desktop-sidebar-header");
    let navigation = rendered_bounds(cx, "desktop-workspace-navigation");
    let palette = rendered_bounds(cx, "desktop-sidebar-command-palette");
    assert!(rendered_bounds(cx, "desktop-sidebar-drag-area").right() <= palette.left());
    assert_eq!(brand.top(), navigation.top());
    assert_eq!(brand.center().y, navigation.center().y);
    assert_eq!(palette.center().y, brand.center().y);
    assert!(palette.left() > brand.center().x && palette.right() <= brand.right());
    #[cfg(target_os = "macos")]
    {
        let logo = rendered_bounds(cx, "desktop-sidebar-brand-logo");
        assert_eq!(logo.left() - brand.left(), gpui::px(88.0));
        workspace.update_in(cx, |_, window, cx| {
            window.toggle_fullscreen();
            cx.notify();
        });
        cx.run_until_parked();
        let fullscreen_logo = rendered_bounds(cx, "desktop-sidebar-brand-logo");
        assert_eq!(fullscreen_logo.left() - brand.left(), gpui::px(16.0));
        assert_eq!(
            rendered_bounds(cx, "desktop-sidebar-command-palette"),
            palette
        );
        workspace.update_in(cx, |_, window, cx| {
            window.toggle_fullscreen();
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(rendered_bounds(cx, "desktop-sidebar-brand-logo"), logo);
    }
    // No Threads tab: the active card (and ⌘K) return to the conversation.
    assert_no_rendered_bounds(cx, "desktop-workspace-threads");
    assert_no_rendered_bounds(cx, "desktop-workspace-mode-code");
    assert_rendered_bounds(cx, "desktop-sidebar-footer");
    // One control row: search, then choose project folder and new thread.
    // There is no project filter; search matches project names instead.
    assert_no_rendered_bounds(cx, "desktop-sidebar-filter");
    let search = rendered_bounds(cx, "desktop-sidebar-search");
    let new_project = rendered_bounds(cx, "desktop-sidebar-new-project");
    let new_thread = rendered_bounds(cx, "desktop-sidebar-new-thread");
    // The crew is its own app, so Chat's sidebar has none of it.
    assert_no_rendered_bounds(cx, "desktop-crew-rail");
    assert_eq!(palette.center().x, new_thread.center().x);
    assert_eq!(palette.size, new_thread.size);
    assert_eq!(
        search.center().y,
        new_project.center().y,
        "{search:?} {new_project:?}"
    );
    assert_eq!(
        search.center().y,
        new_thread.center().y,
        "{search:?} {new_thread:?}"
    );
    assert!(search.right() <= new_project.left() && new_project.right() <= new_thread.left());
    assert_rendered_bounds(cx, thread_row_debug_selector(&general_id));
    assert_rendered_bounds(cx, thread_row_debug_selector(&code_id));

    let original_chat = workspace.update_in(cx, |workspace, window, cx| {
        let chat = workspace
            .active_thread()
            .expect("general thread")
            .chat
            .clone();
        chat.update(cx, |chat, cx| {
            chat.set_composer_draft("Keep this draft".into(), window, cx)
        });
        chat.entity_id()
    });
    // Another app's sidebar has no threads; going back to Chat returns to
    // the same thread with its draft.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(AppView::Calendar, window, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, thread_row_debug_selector(&general_id));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(AppView::Chat, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert_eq!(workspace.active_view, AppView::Chat);
        let chat = &workspace.active_thread().expect("same thread").chat;
        assert_eq!(chat.entity_id(), original_chat);
        assert_eq!(
            chat.read(cx).input_state.read(cx).value().as_str(),
            "Keep this draft"
        );
    });
    assert_rendered_bounds(cx, thread_row_debug_selector(&general_id));
    assert_rendered_bounds(cx, thread_row_debug_selector(&code_id));

    // The square-pen button lets the user start another general chat.
    click_debug_selector(cx, "desktop-sidebar-new-thread");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-project-none");
    cx.run_until_parked();
    let new_general_id = workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_view, AppView::Chat);
        assert_eq!(workspace.threads.len(), 3);
        let thread = workspace
            .active_thread()
            .expect("new chat should become active");
        assert!(thread.project_name.is_empty());
        thread.id.clone()
    });
    assert_rendered_bounds(cx, thread_row_debug_selector(&new_general_id));

    // The card has no delete button; Delete is the thread menu's last row,
    // and ⌘⌫ on the focused card asks the same question.
    hover_debug_selector(cx, thread_row_debug_selector(&new_general_id));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, thread_delete_debug_selector(&new_general_id));
    open_thread_menu_by_right_click(cx, &new_general_id);
    click_debug_selector(cx, "desktop-thread-menu-delete");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "bruhs-prompt");
    assert!(
        !cx.has_pending_prompt(),
        "thread deletion uses the in-app prompt"
    );
    press_key(cx, "escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "bruhs-prompt");
    workspace.update_in(cx, |workspace, _, _| {
        assert_eq!(workspace.active_thread_id.as_ref(), Some(&new_general_id));
        assert_eq!(workspace.threads.len(), 3);
    });
    workspace.update_in(cx, |workspace, window, cx| {
        let entity = workspace.active_thread().unwrap().chat.entity_id();
        workspace
            .sidebar_viewport
            .borrow()
            .row_targets(entity)
            .unwrap()[0]
            .focus(window, cx);
    });
    press_key(cx, "cmd-backspace");
    assert_rendered_bounds(cx, "bruhs-prompt");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.active_thread_id, None);
        assert_eq!(workspace.threads.len(), 2);
        assert!(workspace
            .threads
            .iter()
            .all(|thread| thread.id != new_general_id));
    });

    // Search narrows the list by project name as well as by title.
    for (query, shown, hidden) in [
        ("alpha", &code_id, &general_id),
        ("general", &general_id, &code_id),
    ] {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .sidebar_search
                .update(cx, |input, cx| input.set_value(query, window, cx));
        });
        cx.run_until_parked();
        assert_rendered_bounds(cx, thread_row_debug_selector(shown));
        assert_no_rendered_bounds(cx, thread_row_debug_selector(hidden));
    }
    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .sidebar_search
            .update(cx, |input, cx| input.set_value("", window, cx));
    });
    cx.run_until_parked();

    // Cards select threads; Add project opens the picker from the filter.
    click_debug_selector(cx, thread_row_debug_selector(&code_id));
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.active_thread_id.as_deref(),
            Some(code_id.as_str())
        );
    });
    click_debug_selector(cx, "desktop-sidebar-new-project");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-sidebar-project-filter-menu");
    click_debug_selector(cx, "desktop-sidebar-project-filter-row-0");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(matches!(
            workspace.top_layer,
            Some(super::super::TopLayer::ProjectPicker {
                palette_page: Some(super::super::PalettePickerPage::AddProject),
                thread: None,
                ..
            })
        ));
    });
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");
    click_debug_selector(cx, "desktop-project-cancel");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-command-bar");
}

#[gpui::test]
fn thread_menu_messaging_changes_only_the_selected_card(cx: &mut gpui::TestAppContext) {
    use bruhs_models::thread_link::ThreadAccess;

    let (workspace, cx, active, target) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.toggle_thread_menu(&target, window, cx)
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-menu-messaging");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(active.as_str()));
        assert_eq!(ws.threads[0].chat.read(cx).thread_access, ThreadAccess::Off);
        assert_eq!(
            ws.threads[1].chat.read(cx).thread_access,
            ThreadAccess::Message
        );
    });
}

#[gpui::test]
async fn sidebar_file_drop_opens_target_and_keeps_drafts_separate(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, source_id, target_id) = thread_menu_workspace(cx);
    cx.executor().allow_parking();
    let (source, target) = workspace.update_in(cx, |ws, window, cx| {
        let source = ws.threads[0].chat.clone();
        let target = ws.threads[1].chat.clone();
        source.update(cx, |chat, cx| {
            chat.set_composer_draft("Keep the source draft.".into(), window, cx)
        });
        target.update(cx, |chat, cx| {
            chat.set_composer_draft("Keep the target draft.".into(), window, cx)
        });
        (source, target)
    });
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("sidebar-example.txt");
    std::fs::write(&path, b"File dropped on the conversation").unwrap();
    let position = rendered_bounds(cx, thread_row_debug_selector(&target_id)).center();
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: gpui::ExternalPaths([path].into_iter().collect()),
    });
    cx.simulate_event(gpui::FileDropEvent::Pending { position });
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(target_id.as_str()))
    });
    workspace.update(cx, |ws, cx| ws.select_thread_by_id(&source_id, cx));
    cx.condition(&target, |chat, _| {
        !chat.fixture_ready_composer_files().is_empty()
    })
    .await;
    let files = target.read_with(cx, |chat, cx| {
        assert_eq!(chat.mobile_fixture_draft(cx), "Keep the target draft.");
        assert!(chat.messages.is_empty());
        chat.fixture_ready_composer_files()
    });
    source.read_with(cx, |chat, cx| {
        assert_eq!(chat.mobile_fixture_draft(cx), "Keep the source draft.");
        assert!(chat.fixture_ready_composer_files().is_empty());
    });
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].name, "sidebar-example.txt");
    assert_eq!(
        std::fs::read(&files[0].path).unwrap(),
        b"File dropped on the conversation"
    );
    std::fs::remove_file(&files[0].path).unwrap();
}

#[gpui::test]
fn sidebar_drag_reorders_pins_unpins_and_cancels(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, first, second) = thread_menu_workspace(cx);
    workspace.update(cx, |ws, cx| {
        ws.sidebar_working_section = false;
        ws.threads[0].active_rank = Some(0);
        ws.threads[1].active_rank = Some(1);
        cx.notify();
    });
    cx.run_until_parked();
    start_sidebar_drag(cx, &first);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-shelf-Pinned");
    let second_row = rendered_bounds(cx, thread_row_debug_selector(&second));
    let below_second = gpui::point(second_row.center().x, second_row.bottom() - px(4.));
    move_sidebar_drag(cx, below_second);
    assert!(rendered_bounds(cx, thread_row_debug_selector(&second)).top() < second_row.top());
    submit_sidebar_drag(cx, below_second);
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(first.as_str()));
        let order: Vec<_> = ws
            .sidebar_shelves(cx)
            .active
            .iter()
            .map(|thread| &thread.id)
            .collect();
        assert_eq!(order, [&second, &first]);
    });

    start_sidebar_drag(cx, &first);
    let pin = rendered_bounds(cx, "desktop-sidebar-drop-shelf-Pinned").center();
    move_sidebar_drag(cx, pin);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Pin");
    let preview = rendered_bounds(cx, "desktop-sidebar-thread-drag-preview");
    let pinned_label = rendered_bounds(cx, "desktop-sidebar-drop-shelf-Pinned");
    let active_label = rendered_bounds(cx, "desktop-sidebar-drop-shelf-Active");
    for (rule, label, shelf) in [
        (
            "desktop-sidebar-drop-rule-Pinned",
            "desktop-sidebar-drop-label-Pinned",
            pinned_label,
        ),
        (
            "desktop-sidebar-drop-rule-Active",
            "desktop-sidebar-drop-label-Active",
            active_label,
        ),
    ] {
        let rule = rendered_bounds(cx, rule);
        let label = rendered_bounds(cx, label);
        assert!(label.right() < rule.left());
        assert!(rule.top() >= label.top() && rule.bottom() <= label.bottom());
        assert!(label.top() > shelf.top() && label.bottom() < shelf.bottom());
    }
    assert!(pinned_label.bottom() <= preview.top());
    assert!(preview.bottom() <= active_label.top());
    assert!(active_label.bottom() <= rendered_bounds(cx, thread_row_debug_selector(&second)).top());
    move_sidebar_drag(cx, preview.center());
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Pin");
    move_sidebar_drag(cx, active_label.center());
    assert_no_rendered_bounds(cx, "desktop-sidebar-drop-action-Pin");
    move_sidebar_drag(cx, pin);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Pin");
    press_key(cx, "escape");
    assert_no_rendered_bounds(cx, "desktop-sidebar-drop-shelf-Pinned");
    submit_sidebar_drag(cx, pin);
    assert!(!workspace.read_with(cx, |ws, _| ws.threads[0].pinned));

    start_sidebar_drag(cx, &first);
    move_sidebar_drag(cx, pin);
    submit_sidebar_drag(cx, pin);
    workspace.read_with(cx, |ws, _| {
        assert!(ws.threads[0].pinned);
        assert_eq!(ws.threads[0].pin_rank, Some(0));
        assert_eq!(ws.threads[0].active_rank, Some(1));
    });
    start_sidebar_drag(cx, &first);
    let unpin = rendered_bounds(cx, "desktop-sidebar-drop-shelf-Active").center();
    move_sidebar_drag(cx, unpin);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Unpin");
    let unpin_preview = rendered_bounds(cx, "desktop-sidebar-thread-drag-preview");
    move_sidebar_drag(cx, unpin_preview.center());
    submit_sidebar_drag(cx, unpin_preview.center());
    workspace.update_in(cx, |ws, window, cx| {
        assert!(!ws.threads[0].pinned);
        assert_eq!(ws.threads[0].active_rank, Some(0));
        ws.undo_sidebar(window, cx);
        assert!(ws.threads[0].pinned);
        assert_eq!(ws.snapshot(cx).threads[0].pin_rank, Some(0));
    });
}

#[gpui::test]
fn sidebar_drag_settles_and_restores_parked_rows(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, first, second) = thread_menu_workspace(cx);
    workspace.update(cx, |ws, cx| {
        ws.sidebar_working_section = false;
        cx.notify();
    });
    cx.run_until_parked();
    start_sidebar_drag(cx, &second);
    let settled = rendered_bounds(cx, "desktop-sidebar-drop-shelf-Settled").center();
    move_sidebar_drag(cx, settled);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Settle");
    submit_sidebar_drag(cx, settled);
    workspace.read_with(cx, |ws, _| assert!(ws.threads[1].settled));
    click_debug_selector(cx, "desktop-sidebar-settled-fold");
    cx.run_until_parked();

    workspace.update(cx, |ws, cx| {
        ws.threads[1].updated_at_ms = bruhs_models::EpochMs::UNIX_EPOCH;
        cx.notify();
    });
    cx.run_until_parked();
    start_sidebar_drag(cx, &second);
    let first_row = rendered_bounds(cx, thread_row_debug_selector(&first));
    let active = gpui::point(first_row.center().x, first_row.bottom() - px(4.));
    move_sidebar_drag(cx, active);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Un-settle");
    submit_sidebar_drag(cx, active);
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.thread_section(&second, cx),
            Some(super::super::SidebarSection::Active)
        );
        let saved = &ws.snapshot(cx).threads[1];
        assert_eq!(saved.updated_at_ms, bruhs_models::EpochMs::UNIX_EPOCH);
        assert_eq!(saved.idle_settle_resumed_at, Some(saved.updated_at_ms));
    });

    workspace.update(cx, |ws, cx| {
        ws.sidebar_snoozed_open = true;
        ws.snooze_thread_by_id(
            &second,
            bruhs_models::EpochMs::now().as_millis() + 60_000,
            cx,
        );
    });
    cx.run_until_parked();
    start_sidebar_drag(cx, &second);
    let first_row = rendered_bounds(cx, thread_row_debug_selector(&first));
    let active = gpui::point(first_row.center().x, first_row.bottom() - px(4.));
    move_sidebar_drag(cx, active);
    assert_rendered_bounds(cx, "desktop-sidebar-drop-action-Wake");
    submit_sidebar_drag(cx, active);
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.thread_section(&second, cx),
            Some(super::super::SidebarSection::Active)
        );
        assert!(ws.threads[1].snoozed_until_ms.is_none());
    });
}

#[gpui::test]
fn sidebar_drag_scrolls_held_pointer_at_viewport_edge(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, first, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.sidebar_working_section = false;
        ws.threads[0].active_rank = Some(0);
        ws.threads[1].active_rank = Some(1);
        for rank in 2..24 {
            let mut thread = Workspace::create_thread_with_title(
                String::new(),
                String::new(),
                ws.current_model.clone(),
                ws.permission_mode,
                &format!("Conversation {rank}"),
                window,
                cx,
            );
            thread.active_rank = Some(rank);
            ws.threads.push(thread);
        }
        cx.notify();
    });
    cx.simulate_resize(gpui::size(px(1024.), px(550.)));
    cx.run_until_parked();
    let viewport = workspace.read_with(cx, |ws, _| {
        ws.sidebar_viewport.borrow().list.viewport_bounds()
    });
    let edge = gpui::point(viewport.center().x, viewport.bottom() - px(4.));
    let offset = |cx: &gpui::VisualTestContext| {
        workspace.read_with(cx, |ws, _| {
            let offset = ws.sidebar_viewport.borrow().list.logical_scroll_top();
            (offset.item_ix, offset.offset_in_item)
        })
    };
    start_sidebar_drag(cx, &first);
    let before = offset(cx);
    move_sidebar_drag(cx, edge);
    for _ in 0..12 {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    let scrolled = offset(cx);
    assert!(
        scrolled.0 > before.0,
        "held pointer should scroll a full row"
    );
    assert_no_rendered_bounds(cx, "desktop-sidebar-drop-action-Settle");
    move_sidebar_drag(cx, viewport.center());
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert_eq!(offset(cx), scrolled);
    press_key(cx, "escape");
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    workspace.read_with(cx, |ws, _| assert_eq!(ws.threads[0].active_rank, Some(0)));
}

#[gpui::test]
fn sidebar_f2_renames_an_inactive_thread_without_opening_it(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, active, target) = thread_menu_workspace(cx);
    let row = workspace.read_with(cx, |ws, _| {
        let thread = ws
            .threads
            .iter()
            .find(|thread| thread.id == target)
            .unwrap();
        ws.sidebar_viewport
            .borrow()
            .row_targets(thread.chat.entity_id())
            .unwrap()[0]
            .clone()
    });
    cx.update(|window, cx| row.focus(window, cx));
    press_key(cx, "f2");
    cx.simulate_input("Discard this");
    press_key(cx, "escape");
    assert_eq!(keys::focused(cx), Some(row.clone()));
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.threads[1].chat.read(cx).thread_title, "Alpha session");
    });
    open_thread_menu_by_pointer(cx, &target);
    click_debug_selector(cx, "desktop-thread-menu-rename");
    cx.simulate_input("  Renamed from sidebar  ");
    press_key(cx, "enter");
    assert_eq!(keys::focused(cx), Some(row));
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(active.as_str()));
        assert_eq!(
            ws.threads[1].chat.read(cx).thread_title,
            "Renamed from sidebar"
        );
    });
    let selector = thread_row_debug_selector(&target);
    click_debug_selector(cx, selector);
    cx.run_until_parked();
    double_click_debug_selector(cx, selector);
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert!(ws.sidebar_rename.is_some()));
    press_key(cx, "escape");
}

#[gpui::test]
fn sidebar_arrows_move_focus_without_opening_a_thread(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, active, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        let entity = ws.threads[0].chat.entity_id();
        ws.sidebar_viewport.borrow().row_targets(entity).unwrap()[0].focus(window, cx);
    });
    press_key(cx, "home");
    let first = keys::focused(cx).expect("first conversation receives focus");
    press_key(cx, "down");
    let second = keys::focused(cx).expect("second conversation receives focus");
    assert_ne!(first, second);
    press_key(cx, "up");
    assert_eq!(keys::focused(cx), Some(first));
    press_key(cx, "end");
    assert_eq!(keys::focused(cx), Some(second));
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(active.as_str()));
    });
}

#[gpui::test]
fn thread_menu_opens_settings_for_the_clicked_threads_original_project(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    open_thread_menu_by_right_click(cx, &general);
    assert_no_rendered_bounds(cx, "desktop-thread-menu-project-settings");
    press_key(cx, "escape");

    workspace.update_in(cx, |ws, _, cx| {
        ws.threads[1].chat.update(cx, |chat, _| {
            chat.project_settings_root = Some("/tmp/original".into());
        });
    });
    open_thread_menu_by_right_click(cx, &code);
    click_debug_selector(cx, "desktop-thread-menu-project-settings");
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_section, super::super::SettingsSection::Projects);
        assert_eq!(ws.settings_project_scope, "/tmp/original");
        assert_eq!(ws.active_thread_id.as_deref(), Some(general.as_str()));
        assert!(!ws.thread_menu_has_focus(window));
    });
}
