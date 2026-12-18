use super::{status_pulse_opacity, thread_matches, CardStatus};
use crate::app_state::DesktopState;

#[test]
fn the_agent_status_says_who_needs_you_first() {
    let activity = |working, waiting| super::AgentActivity {
        working,
        waiting,
        first_waiting: None,
    };
    assert_eq!(activity(0, 0).label(), None);
    assert_eq!(activity(2, 0).label().as_deref(), Some("2 working"));
    assert_eq!(activity(0, 1).label().as_deref(), Some("1 needs you"));
    assert_eq!(
        activity(3, 1).label().as_deref(),
        Some("1 needs you, 3 working")
    );
}

#[gpui::test]
fn each_app_shows_only_its_own_list(cx: &mut gpui::TestAppContext) {
    use bruhs_models::AppView;
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-sidebar-threads").is_some());
    assert!(cx.debug_bounds("desktop-sidebar-search").is_some());
    assert!(cx.debug_bounds("desktop-crew-rail").is_none());
    for (view, mode) in [
        (AppView::Inbox, super::SidebarMode::Inbox),
        (AppView::Calendar, super::SidebarMode::Calendar),
        (AppView::Tasks, super::SidebarMode::Tasks),
        (AppView::Meetings, super::SidebarMode::Meetings),
        (AppView::Crew, super::SidebarMode::Crew),
        (AppView::Knowledge, super::SidebarMode::Knowledge),
        (AppView::Life, super::SidebarMode::Life),
        (AppView::Search, super::SidebarMode::Search),
        (AppView::People, super::SidebarMode::People),
        (AppView::Automations, super::SidebarMode::Automations),
    ] {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.activate_sidebar_view(view.clone(), window, cx);
            assert_eq!(workspace.sidebar_mode(), mode, "{view:?}");
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("desktop-sidebar-threads").is_none(),
            "{view:?} draws no threads"
        );
        assert!(
            cx.debug_bounds("desktop-sidebar-search").is_none(),
            "{view:?} has no thread search"
        );
        assert_eq!(
            cx.debug_bounds("desktop-crew-rail").is_some(),
            mode == super::SidebarMode::Crew,
            "{view:?}: the crew only in Crew"
        );
        assert_eq!(
            cx.debug_bounds("desktop-inbox-sidebar").is_some(),
            mode == super::SidebarMode::Inbox,
            "{view:?}: the Inbox views only in Inbox"
        );
        assert_eq!(
            cx.debug_bounds("desktop-calendar-sidebar").is_some(),
            mode == super::SidebarMode::Calendar,
            "{view:?}: the month and calendars only in Calendar"
        );
        assert_eq!(
            cx.debug_bounds("desktop-project-sidebar").is_some(),
            mode == super::SidebarMode::Tasks,
            "{view:?}: the projects only in Tasks"
        );
        assert_eq!(
            cx.debug_bounds("desktop-meetings-sidebar").is_some(),
            mode == super::SidebarMode::Meetings,
            "{view:?}: the folders only in Meetings"
        );
        assert_eq!(
            cx.debug_bounds("desktop-knowledge-sidebar").is_some(),
            mode == super::SidebarMode::Knowledge,
            "{view:?}: the record kinds only in Knowledge"
        );
        assert_eq!(
            cx.debug_bounds("desktop-life-sidebar").is_some(),
            mode == super::SidebarMode::Life,
            "{view:?}: Finance and Health only in Life"
        );
        for (selector, own) in [
            ("desktop-search-sidebar", super::SidebarMode::Search),
            ("desktop-people-sidebar", super::SidebarMode::People),
            (
                "desktop-automations-sidebar",
                super::SidebarMode::Automations,
            ),
        ] {
            assert_eq!(
                cx.debug_bounds(selector).is_some(),
                mode == own,
                "{view:?}: {selector} only in its own app"
            );
        }
        assert!(cx.debug_bounds("desktop-sidebar-apps-trigger").is_some());
    }
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(AppView::Chat, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-sidebar-threads").is_some());
}

#[gpui::test]
fn sidebar_unpinned_card_hover_shows_details_and_keeps_quick_actions_local(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;
    let (workspace, cx, selected, target) = super::super::tests::thread_menu_workspace(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.threads[1].branch = Some("main".into());
        cx.notify();
    });
    cx.run_until_parked();
    let key = super::element_key(&target);
    let selector = |name| Box::leak(format!("desktop-thread-{name}-{key}").into_boxed_str());
    let row = cx.debug_bounds(selector("row")).unwrap();
    cx.simulate_mouse_move(row.center(), None, Modifiers::default());
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    let hover = cx.debug_bounds("desktop-sidebar-thread-hover").unwrap();
    let row = cx.debug_bounds(selector("row")).unwrap();
    assert!(hover.left() >= row.right());
    assert!((hover.top() - row.top()).abs() <= gpui::px(1.));

    let snooze = cx.debug_bounds(selector("quick-snooze")).unwrap();
    let title = cx.debug_bounds(selector("card-title")).unwrap();
    assert!(title.right() <= snooze.left());
    let settle = cx.debug_bounds(selector("quick-settle")).unwrap();
    let icon = cx.debug_bounds(selector("quick-settle-icon")).unwrap();
    let label = cx.debug_bounds(selector("quick-settle-label")).unwrap();
    let padding = super::px(super::SIDEBAR_CARD_SETTLE_X_PADDING_PX);
    assert!(icon.left() - settle.left() >= padding - gpui::px(1.));
    assert!(settle.right() - label.right() >= padding - gpui::px(1.));
    cx.simulate_click(snooze.center(), Modifiers::default());
    cx.run_until_parked();
    let menu = cx.debug_bounds("desktop-thread-menu").unwrap();
    assert!((menu.left() - snooze.left()).abs() <= gpui::px(1.));
    assert!(cx.debug_bounds("desktop-thread-menu-hour").is_some());
    assert!(cx.debug_bounds("desktop-thread-menu-pin").is_none());
    assert!(cx.debug_bounds("desktop-sidebar-thread-hover").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.simulate_mouse_move(row.center(), None, Modifiers::default());
    cx.run_until_parked();
    let settle = cx.debug_bounds(selector("quick-settle")).unwrap();
    cx.simulate_click(settle.center(), Modifiers::default());
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(
            workspace.active_thread_id.as_deref(),
            Some(selected.as_str())
        );
        assert!(
            workspace
                .threads
                .iter()
                .find(|thread| thread.id == target)
                .unwrap()
                .settled
        );
    });
}

#[gpui::test]
fn sidebar_card_keeps_only_the_provider_logo_when_the_model_name_cannot_fit(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, target) = super::super::tests::thread_menu_workspace(cx);
    workspace.update(cx, |workspace, cx| {
        let thread = &mut workspace.threads[1];
        thread.branch = Some("main".into());
        thread
            .chat
            .update(cx, |chat, _| chat.model_id = "claude-sonnet-4-6".into());
        cx.notify();
    });
    cx.run_until_parked();
    let key = super::element_key(&target);
    let selector =
        |name| Box::leak(format!("desktop-thread-{name}-{key}").into_boxed_str()) as &'static str;
    let compact = cx.debug_bounds(selector("row")).unwrap();
    let title = cx.debug_bounds(selector("card-title")).unwrap();
    let project = cx.debug_bounds(selector("card-project")).unwrap();
    let branch = cx.debug_bounds(selector("card-branch")).unwrap();
    assert!(title.bottom() <= project.top());
    assert!(branch.left() >= project.right());
    assert!(cx.debug_bounds("desktop-thread-card-model-name").is_none());
    workspace.update(cx, |workspace, cx| {
        workspace.select_thread_by_id(&target, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds(selector("row")).unwrap().size.height > compact.size.height);
    assert!(cx.debug_bounds("desktop-thread-card-model-name").is_some());

    workspace.update(cx, |workspace, cx| {
        workspace.threads[1].branch = Some("feature/longer-project-checkout-names".into());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-thread-card-model-name").is_none());
    let model = cx.debug_bounds("desktop-thread-card-model").unwrap();
    assert_eq!(
        model.size.width,
        super::px(crate::assets::PROVIDER_LOGO_SIZE_PX)
    );
}

#[gpui::test]
fn sidebar_card_uses_the_recorded_models_and_handoff_origin(cx: &mut gpui::TestAppContext) {
    use crate::views::chat::Message;
    let (workspace, cx, parent, child) = super::super::tests::thread_menu_workspace(cx);
    workspace.update(cx, |workspace, cx| {
        workspace
            .thread_origins
            .insert(child, super::super::thread_details::Origin::Handoff(parent));
        let source = &workspace.threads[0];
        source.chat.update(cx, |chat, _| {
            chat.messages.push(Message::assistant_streaming(
                1,
                Some("claude-sonnet-4-6".into()),
            ));
        });
        let target = &workspace.threads[1];
        target
            .chat
            .update(cx, |chat, _| chat.model_id = "gpt-5.4".into());
        let draft = workspace.card_identity(target, cx);
        assert!(draft.has_meta);
        assert_eq!(draft.model.id, "gpt-5.4");
        assert!(draft.model.description(cx).contains("Handoff parent model"));
        target.chat.update(cx, |chat, _| {
            chat.messages
                .push(Message::assistant_streaming(2, Some("gpt-5.4".into())));
            chat.messages.push(Message::assistant_streaming(
                3,
                Some("claude-opus-4-6".into()),
            ));
            chat.model_id = "claude-sonnet-4-6".into();
        });
        let recorded = workspace.card_identity(target, cx);
        assert_eq!(recorded.model.id, "claude-opus-4-6");
        assert!(recorded.model.description(cx).contains("Earlier model:"));
    });
}

/// Web `bruhs-status-pulse`'s keyframes.
#[test]
fn the_working_mark_pulses_like_web() {
    assert_eq!(status_pulse_opacity(0.0), 1.0);
    assert_eq!(status_pulse_opacity(0.39), 1.0);
    assert!((status_pulse_opacity(0.45) - 0.725).abs() < 1e-4);
    assert_eq!(status_pulse_opacity(0.5), 0.45);
    assert_eq!(status_pulse_opacity(0.89), 0.45);
    assert!((status_pulse_opacity(0.95) - 0.725).abs() < 1e-4);
    assert!((status_pulse_opacity(1.0) - 1.0).abs() < 1e-4);
}

/// Like web's `animate-status-pulse`, a Working card's mark pulses
/// unless the system asks for reduced motion; the mark itself stays.
#[gpui::test]
fn the_working_mark_pulses_only_with_motion(cx: &mut gpui::TestAppContext) {
    use super::super::{element_key, performance_tests::fixture};
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let id = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("proj".into(), "/tmp/bruhs-pulse".into(), window, cx);
        let thread = workspace.threads.last().expect("a thread");
        thread.chat.update(cx, |chat, _| chat.is_streaming = true);
        let id = thread.id.clone();
        workspace.sidebar_working_open = true;
        cx.notify();
        id
    });
    let key = element_key(&id);
    let pulse: &'static str =
        Box::leak(format!("desktop-thread-card-pulse-{key}").into_boxed_str());
    let mark: &'static str =
        Box::leak(format!("desktop-thread-card-status-{key}").into_boxed_str());
    for reduced in [false, true] {
        cx.update(|_, cx| crate::motion::set_reduced_motion(reduced, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds(mark).is_some(), "the Working mark shows");
        assert_eq!(
            cx.debug_bounds(pulse).is_some(),
            !reduced,
            "reduced: {reduced}"
        );
    }
}

#[gpui::test]
fn thread_with_running_teamwork_task_shows_working_status_after_turn_ends(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::{element_key, performance_tests::fixture};
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    let (id, task_id) = workspace.update_in(cx, |workspace, window, cx| {
        workspace.new_thread_in_project("proj".into(), "/tmp/bruhs-teamwork".into(), window, cx);
        let thread = workspace.threads.last().expect("a thread");
        let id = thread.id.clone();
        let task = cx.global::<DesktopState>().app.registry().register(
            id.clone(),
            bruhs_core::TaskKind::Swarm,
            "builder-1",
            serde_json::json!({ "worker_name": "builder-1", "persists_after_turn": true }),
        );
        workspace.sidebar_working_open = true;
        cx.notify();
        (id, task.id)
    });
    cx.run_until_parked();
    let key = element_key(&id);
    let mark: &'static str =
        Box::leak(format!("desktop-thread-card-status-{key}").into_boxed_str());
    assert!(
        cx.debug_bounds(mark).is_some(),
        "Working mark must show while teamwork worker runs even when not streaming"
    );
    assert!(
        cx.debug_bounds("desktop-chat-active-runs").is_some(),
        "Active runs strip must surface running background tasks directly in chat"
    );
    workspace.update_in(cx, |workspace, _window, cx| {
        let thread = workspace.threads.iter().find(|t| t.id == id).unwrap();
        assert!(!thread.chat.read(cx).is_streaming);
        assert_eq!(workspace.card_status(thread, cx), CardStatus::Working);
        cx.global::<DesktopState>()
            .app
            .registry()
            .stop_task(&task_id)
            .unwrap();
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("desktop-chat-active-runs").is_none(),
        "Active runs strip hides once all background runs stop"
    );
    workspace.update_in(cx, |workspace, _window, cx| {
        let thread = workspace.threads.iter().find(|t| t.id == id).unwrap();
        assert_ne!(workspace.card_status(thread, cx), CardStatus::Working);
    });
}

#[test]
fn search_matches_titles_and_project_names() {
    assert!(thread_matches("bruhs", "Fix login", ""));
    assert!(thread_matches("", "Groceries", "  "));
    assert!(thread_matches("bruhs", "Add tests", "TEST"));
    assert!(thread_matches("bruhs-ai", "Fix login", "Bruhs"));
    assert!(!thread_matches("bruhs", "Add tests", "login"));
    assert!(!thread_matches("", "Groceries", "bruhs"));
}
