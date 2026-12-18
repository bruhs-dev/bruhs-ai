use super::*;

#[gpui::test]
fn desktop_sidebar_project_filter_searches_extends_and_clears_without_switching_chat(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, general, alpha) = thread_menu_workspace(cx);
    let beta = workspace.update_in(cx, |ws, window, cx| {
        for (name, path) in [("Alpha", "/tmp/alpha"), ("Beta", "/tmp/beta")] {
            ws.remember_project(
                DesktopProjectLocation {
                    name: name.into(),
                    path: path.into(),
                },
                cx,
            );
        }
        let thread = ws.build_project_thread("Beta".into(), "/tmp/beta".into(), window, cx);
        let id = thread.id.clone();
        ws.threads.push(thread);
        cx.notify();
        id
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-new-project");
    assert_eq!(
        rendered_bounds(cx, "desktop-sidebar-project-filter-menu").left(),
        rendered_bounds(cx, "desktop-sidebar-new-project").left(),
    );
    cx.simulate_input("Alpha");
    keys::press(cx, "enter");
    assert_no_rendered_bounds(cx, "desktop-sidebar-project-filter-menu");
    assert_rendered_bounds(cx, thread_row_debug_selector(&alpha));
    assert_no_rendered_bounds(cx, thread_row_debug_selector(&beta));
    assert_no_rendered_bounds(cx, thread_row_debug_selector(&general));
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(general.as_str()))
    });

    click_debug_selector(cx, "desktop-sidebar-new-project");
    cx.simulate_input("Beta");
    keys::press(cx, "shift-enter");
    assert_rendered_bounds(cx, "desktop-sidebar-project-filter-menu");
    assert_rendered_bounds(cx, thread_row_debug_selector(&alpha));
    assert_rendered_bounds(cx, thread_row_debug_selector(&beta));
    assert_no_rendered_bounds(cx, thread_row_debug_selector(&general));
    keys::press(cx, "escape");
    assert_no_rendered_bounds(cx, "desktop-sidebar-project-filter-menu");
    assert!(workspace.update_in(cx, |ws, window, _| ws
        .sidebar_project_filter_focus
        .is_focused(window)));

    click_debug_selector(cx, "desktop-sidebar-new-project");
    click_debug_selector(cx, "desktop-sidebar-project-filter-row-1");
    assert_rendered_bounds(cx, thread_row_debug_selector(&general));
    workspace.read_with(cx, |ws, cx| {
        assert!(ws.snapshot(cx).sidebar_project_filter.is_empty())
    });

    click_debug_selector(cx, "desktop-sidebar-new-project");
    cx.simulate_input("Alpha");
    keys::press(cx, "enter");
    click_debug_selector(cx, "desktop-sidebar-new-thread");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.active_thread().expect("new thread").project_path,
            "/tmp/alpha"
        );
        assert_eq!(ws.snapshot(cx).sidebar_project_filter.len(), 1);
    });
}

#[gpui::test]
fn the_tasks_bar_narrows_inside_the_top_bar(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let captured = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().expect("workspace");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Tasks;
        workspace.sidebar_visible = true;
        workspace.task_view_mode = DesktopTaskViewMode::List;
        cx.notify();
    });
    for width in [1280.0, 900.0, 640.0, 420.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.0)));
        cx.run_until_parked();
        let bar = cx
            .debug_bounds("desktop-workspace-navigation")
            .expect("the top bar");
        let mut controls = vec!["desktop-task-open-create"];
        controls.push(if cx.debug_bounds("desktop-task-view-list").is_some() {
            "desktop-task-view-list"
        } else {
            "desktop-task-view-menu"
        });
        if cx.debug_bounds("desktop-task-open-projects").is_some() {
            controls.push("desktop-task-open-projects");
        }
        for control in controls {
            let bounds = cx.debug_bounds(control).expect(control);
            assert!(
                bounds.top() >= bar.top()
                    && bounds.bottom() <= bar.bottom()
                    && bounds.right() <= bar.right(),
                "{control} at {width}: {bounds:?} outside {bar:?}"
            );
        }
        if width < 700.0 {
            assert!(
                cx.debug_bounds("desktop-task-view-menu").is_some(),
                "narrow, List and Board are a menu"
            );
        }
    }
    // The menu works from the keyboard: Enter on the focused trigger
    // opens it, Down lands on List, a second Down on Board.
    click_debug_selector(cx, "desktop-task-view-menu");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.task_view_mode_menu_open, "Enter opens the menu");
    });
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.task_view_mode, DesktopTaskViewMode::Board);
        assert!(!workspace.task_view_mode_menu_open);
    });
}

#[gpui::test]
fn a_narrow_bar_truncates_the_subtitle_before_the_title(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let captured = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().expect("workspace");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Meetings;
        cx.notify();
    });
    // At 200% text too, where the title's ellipsis first showed.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.set_zoom(2.0, window, cx)
    });
    let full = cx
        .debug_bounds("desktop-page-heading")
        .expect("title")
        .size
        .width;
    for width in [1280.0, 960.0, 800.0, 720.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.0)));
        cx.run_until_parked();
        let title = cx.debug_bounds("desktop-page-heading").expect("title");
        let subtitle = cx.debug_bounds("desktop-page-subtitle").expect("subtitle");
        assert!(
            title.size.width == full || subtitle.size.width == gpui::px(0.0),
            "at {width} the title shrank to {:?} while the subtitle still has {:?}",
            title.size.width,
            subtitle.size.width
        );
    }
}

#[gpui::test]
fn the_life_bar_narrows_inside_the_top_bar(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let captured = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().expect("workspace");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Life;
        workspace.life_tab = bruhs_models::LifeSection::Health;
        workspace.sidebar_visible = true;
        cx.notify();
    });
    for width in [1280.0, 900.0, 640.0, 420.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.0)));
        cx.run_until_parked();
        let bar = cx
            .debug_bounds("desktop-workspace-navigation")
            .expect("the top bar");
        // Docked, Finance and Health are the sidebar's; otherwise the bar
        // has the tabs or, narrowest, the menu.
        let docked = cx.debug_bounds("desktop-life-sidebar").is_some();
        let tabs = cx.debug_bounds("life-tab-health").is_some();
        let menu = cx.debug_bounds("desktop-life-section-menu").is_some();
        assert_eq!(
            usize::from(docked) + usize::from(tabs) + usize::from(menu),
            1,
            "at {width} one way to switch: sidebar {docked}, tabs {tabs}, menu {menu}"
        );
        let mut controls = vec!["life-primary-entry", "ask-agent-about-life"];
        if tabs {
            controls.push("life-tab-health");
        }
        if menu {
            controls.push("desktop-life-section-menu");
        }
        for control in controls {
            let bounds = cx.debug_bounds(control).expect(control);
            assert!(
                bounds.top() >= bar.top()
                    && bounds.bottom() <= bar.bottom()
                    && bounds.right() <= bar.right(),
                "{control} at {width}: {bounds:?} outside {bar:?}"
            );
        }
        if width < 480.0 {
            assert!(menu, "narrowest, Finance and Health are a menu");
        }
    }
    // Docked, the sidebar switches the section.
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-life-sidebar-finance");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.life_tab, bruhs_models::LifeSection::Finance);
    });
    click_debug_selector(cx, "desktop-life-sidebar-health");
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(gpui::px(420.0), gpui::px(800.0)));
    cx.run_until_parked();
    // Enter opens the menu, Down lands on Health (the current one), Up
    // on Finance, and Enter picks it.
    click_debug_selector(cx, "desktop-life-section-menu");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.life_section_menu_open, "Enter opens the menu");
    });
    cx.simulate_keystrokes("down up enter");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.life_tab, bruhs_models::LifeSection::Finance);
        assert!(!workspace.life_section_menu_open);
    });
}

#[gpui::test]
fn knowledge_kinds_are_the_sidebar_list_while_it_is_docked(cx: &mut gpui::TestAppContext) {
    use bruhs_models::models::ui::KnowledgeKindFilter;
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state should initialize"));
    });
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let captured = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().expect("workspace");
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.active_view = AppView::Knowledge;
        workspace.sidebar_visible = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-knowledge-sidebar").is_some());
    assert!(
        cx.debug_bounds("desktop-knowledge-kind-All").is_none(),
        "docked, the page leaves the kinds to the sidebar"
    );
    click_debug_selector(cx, "desktop-knowledge-sidebar-Sources");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(
            workspace.library_pages.knowledge_kind,
            KnowledgeKindFilter::Sources
        );
    });
    // Hidden, the page has its tabs back.
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.sidebar_visible = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-knowledge-kind-All").is_some());
}

#[gpui::test]
fn the_search_sidebar_chooses_an_app_and_starts_at_the_first_hit(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = docked_workspace(cx, AppView::Search, 800.0);
    workspace.update(cx, |workspace, _| workspace.search_selected = 3);
    click_debug_selector(cx, "desktop-search-sidebar-people");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(
            workspace.search_app_filter,
            Some(super::super::library_sidebar_ui::SearchApp::People)
        );
        assert_eq!(workspace.search_selected, 0);
    });
    click_debug_selector(cx, "desktop-search-sidebar-all");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.search_app_filter, None)
    });
}

#[gpui::test]
fn the_people_sidebar_filters_by_tracking_and_voice(cx: &mut gpui::TestAppContext) {
    use super::super::library_sidebar_ui::PeopleFilter;
    let mut tracked = bruhs_models::PersonProfile::new("Ada");
    tracked.tracked = true;
    tracked.voice_embedding = Some(vec![0.5]);
    let mut quiet = bruhs_models::PersonProfile::new("Grace");
    quiet.tracked = false;
    quiet.voice_embedding = None;
    let kept = |filter: PeopleFilter| {
        [&tracked, &quiet]
            .into_iter()
            .filter(|person| filter.keeps(person))
            .map(|person| person.display_name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(PeopleFilter::All), ["Ada", "Grace"]);
    assert_eq!(kept(PeopleFilter::Tracked), ["Ada"]);
    assert_eq!(kept(PeopleFilter::NotTracked), ["Grace"]);
    assert_eq!(kept(PeopleFilter::Voice), ["Ada"]);

    let (workspace, cx) = docked_workspace(cx, AppView::People, 800.0);
    click_debug_selector(cx, "desktop-people-sidebar-not-tracked");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.people_filter, PeopleFilter::NotTracked);
    });
}

#[gpui::test]
fn the_workflows_sidebar_scrolls_a_section_to_the_top(cx: &mut gpui::TestAppContext) {
    // Short enough that Audit timeline starts below the fold.
    let (workspace, cx) = docked_workspace(cx, AppView::Automations, 420.0);
    cx.run_until_parked();
    let current = |workspace: &Workspace| {
        workspace.automation_anchors.current(
            super::super::library_sidebar_ui::AUTOMATION_SECTIONS.map(|(key, _, _)| key),
            &workspace.automations_scroll,
        )
    };
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(
            current(workspace),
            Some("mcp"),
            "the first section at the top"
        );
    });
    click_debug_selector(cx, "desktop-automations-sidebar-audit");
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        let scroll = &workspace.automations_scroll;
        let audit = workspace
            .automation_anchors
            .position("audit")
            .expect("audit is measured");
        let offset = scroll.offset().y;
        assert!(offset < gpui::px(0.0), "the page scrolled");
        let at_bottom = offset <= -scroll.max_offset().y + gpui::px(0.5);
        assert!(
            at_bottom || (offset + audit - gpui::px(16.0)).abs() < gpui::px(1.0),
            "audit sits 16px under the top, or the page is at its end: {offset:?} {audit:?}"
        );
        assert_eq!(
            current(workspace),
            Some("audit"),
            "the row it chose is marked"
        );
    });
    // Scrolled back by hand, the mark follows the page.
    workspace.update(cx, |workspace, cx| {
        workspace
            .automations_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        cx.notify();
    });
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(current(workspace), Some("mcp"));
    });
}

#[gpui::test]
fn whiteboards_actions_live_in_the_top_bar(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = docked_workspace(cx, AppView::Whiteboards { board_id: None }, 800.0);
    cx.run_until_parked();
    // No folder yet: the page offers one, and the bar offers nothing that
    // would fail without it.
    for action in [
        "desktop-whiteboard-new",
        "desktop-whiteboard-import",
        "desktop-whiteboard-commands",
    ] {
        assert!(cx.debug_bounds(action).is_none(), "{action} needs a folder");
    }
    let folder = bruhs_os::temp::tempdir().unwrap();
    workspace.update(cx, |workspace, cx| {
        workspace.recent_projects = vec![DesktopProjectLocation {
            path: folder.path().to_string_lossy().into_owned(),
            name: "boards".into(),
        }];
        cx.notify();
    });
    cx.run_until_parked();
    cx.run_until_parked();
    let new_board = cx
        .debug_bounds("desktop-whiteboard-new")
        .expect("New board is in the bar once there is a folder");
    assert!(
        new_board.bottom() <= gpui::px(44.0),
        "the actions share the 44px top bar: {new_board:?}"
    );
    // No board is open, so there is no list to go back to.
    assert!(cx.debug_bounds("desktop-whiteboard-all").is_none());
    // Narrow, the actions keep their row as icons.
    let wide = cx
        .debug_bounds("desktop-whiteboard-import")
        .expect("Import")
        .size
        .width;
    cx.simulate_resize(gpui::size(gpui::px(640.0), gpui::px(800.0)));
    workspace.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.run_until_parked();
    let import = cx
        .debug_bounds("desktop-whiteboard-import")
        .expect("Import");
    assert!(import.size.width < wide, "{wide:?} -> {import:?}");
    assert!(import.bottom() <= gpui::px(44.0));
}
