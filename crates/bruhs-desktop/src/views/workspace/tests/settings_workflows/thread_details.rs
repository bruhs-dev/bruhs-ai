use super::*;

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_profiles_keep_data_identities_across_settings_and_restart(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::browser_preferences::BrowserPreferences;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::super::SettingsSection::Browser, cx);
        let prefs = cx.default_global::<BrowserPreferences>();
        let work = prefs.add_profile("Work").unwrap();
        assert!(prefs.add_profile(" work ").is_err());
        let personal = prefs.add_profile("Personal").unwrap();
        assert_ne!(work, personal);
        prefs.default_profile = Some(work);
        let state = workspace.snapshot(cx).browser_preferences.unwrap();
        let json = serde_json::to_vec(&state).unwrap();
        let mut loaded: BrowserPreferences = serde_json::from_slice(&json).unwrap();
        assert_eq!(loaded.page_settings().profile, Some(work));
        loaded.restore_defaults();
        assert_eq!(loaded.page_settings().profile, None);
        assert_eq!(loaded.profiles, state.profiles);
    });
}

#[gpui::test]
fn project_defaults_affect_only_new_threads_in_the_selected_folder(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let model = bruhs_models::agent::MODEL_CATALOG
            .iter()
            .find(|m| m.id != workspace.current_model)
            .unwrap()
            .id;
        let environment = workspace.current_model.clone();
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::super::SettingsSection::Projects, cx);
        workspace.select_settings_option(
            "settings-project-defaults-scope",
            "/test/one/api",
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::super::SETTINGS_MODEL_DROPDOWN_ID,
            model,
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::super::SETTINGS_ACCESS_MODE_DROPDOWN_ID,
            "plan",
            window,
            cx,
        );
        workspace.select_settings_option("settings-worktree-remote", "on", window, cx);
        workspace.select_settings_option("settings-worktree-submodules", "recursive", window, cx);
        workspace.new_thread_in_project("api".into(), "/test/one/api".into(), window, cx);
        let first = workspace.active_thread().unwrap();
        assert_eq!(first.chat.read(cx).model_id, environment);
        assert_eq!(first.chat.read(cx).permission_mode, PermissionMode::Plan);
        assert_eq!(
            first.chat.read(cx).worktree_prefs.submodules,
            bruhs_models::logic::run_place::WorktreeSubmodules::Recursive
        );
        assert!(first.chat.read(cx).worktree_prefs.start_from_remote);
        assert!(!workspace.worktree_prefs.start_from_remote);
        let snapshot = first.snapshot(cx);
        let restored = Workspace::create_thread_from_persisted(
            snapshot,
            &environment,
            PermissionMode::Default,
            window,
            cx,
        );
        assert_eq!(restored.chat.read(cx).permission_mode, PermissionMode::Plan);
        workspace.new_thread_in_project("api".into(), "/test/two/api".into(), window, cx);
        assert_eq!(
            workspace.active_thread().unwrap().chat.read(cx).model_id,
            environment
        );
        workspace.select_settings_option(
            super::super::super::SETTINGS_MODEL_DROPDOWN_ID,
            "inherit",
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::super::SETTINGS_ACCESS_MODE_DROPDOWN_ID,
            "inherit",
            window,
            cx,
        );
        workspace.select_settings_option("settings-worktree-remote", "inherit", window, cx);
        workspace.select_settings_option("settings-worktree-submodules", "inherit", window, cx);
        assert!(workspace.snapshot(cx).project_defaults.is_empty());
    });
}

#[gpui::test]
fn pull_links_use_the_native_review_then_follow_the_browser_preference(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::workspace::DesktopBranchPull;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let url = "https://github.com/example/repo/pull/42";
        workspace.branch_pull = Some(DesktopBranchPull {
            number: 42,
            title: "Example change".into(),
            url: url.into(),
            state: "open".into(),
        });
        workspace.open_web_link(&bruhs_ui::text::OpenWebLink(url.into()), window, cx);
        assert!(workspace.pull_panel_visible);
        assert_eq!(workspace.displayed_pull().unwrap().title, "Example change");
        if crate::views::preview_panel::WebViewHost::available() {
            workspace.change_browser_preference("settings-browser-link-target", "app", cx);
            let comment = format!("{url}#discussion_r123");
            workspace.open_web_link(&bruhs_ui::text::OpenWebLink(comment.clone()), window, cx);
            assert_eq!(
                workspace.preview_panel.read(cx).url(),
                Some(comment.as_str())
            );
            workspace.diff_panel.update(cx, |panel, cx| {
                let mut prefs = panel.prefs;
                prefs.open_pull_links_in_app = false;
                panel.set_preferences(prefs, cx)
            });
            workspace.open_web_link(&bruhs_ui::text::OpenWebLink(url.into()), window, cx);
            assert_eq!(workspace.preview_panel.read(cx).url(), Some(url));
        }
    });
}

#[gpui::test]
fn settlement_choices_apply_to_project_scope(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.settings_project_scope = "/one".into();
        workspace.select_settings_option("settings-inactive-settlement", "off", window, cx);
        assert_eq!(workspace.idle_settle_after_ms("/one"), None);
        assert!(workspace.idle_settle_after_ms("/two").is_some());
        workspace.select_settings_option("settings-inactive-settlement", "inherit", window, cx);
        assert_eq!(
            workspace.idle_settle_after_ms("/one"),
            workspace.idle_settle_after_ms("/two")
        );
    });
}

#[gpui::test]
fn scheduled_webhook_history_refreshes_and_returns_to_its_task(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let request = json!({"id":"issue","outcome":"filtered","filter_reason":"Filter 1 (body.status) did not match.","received_at":1700000000000_i64});
    let detail = json!({"summary":request,"headers":"x-source: tracker","query":"lane: inbox","body":"status=held","body_truncated":false,"signature_verified":true});
    let worker = std::thread::spawn(move || {
        for (path, body) in [
            ("/api/reactive/tasks/task/deliveries", json!([])),
            ("/api/reactive/tasks/task/deliveries", json!([request])),
            ("/api/reactive/tasks/task/deliveries/issue", detail),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with(&format!("GET {path} ")), "{line}");
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = body.to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window,cx| {
        ws.reactive_automations.update(cx,|panel,cx| {
            panel.set_delivery_test_client(crate::server_client::ServerClient::new(&base,&base).unwrap());
            panel.show_snapshot_for_test(serde_json::from_value(json!({
                "events":[],"runs":[],"proposals":[],
                "agents":[{"id":"clerk","name":"Review issues","instructions":"Review issues","model":"codex","project_path":"/repo","enabled":true}],
                "sources":[{"id":"issues","name":"Issues","kind":{"type":"webhook"},"enabled":true}],
                "subscriptions":[
                    {"id":"task","agent_id":"clerk","source_id":"issues","instructions":"Review opened issues","enabled":true},
                    {"id":"triage","agent_id":"clerk","source_id":"issues","instructions":"Triage issues","enabled":true,"task_title":"Evening triage"}
                ]
            })).unwrap(),cx);
        });
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Deliveries");
    assert!(cx.debug_bounds("delivery-empty").is_some());
    assert!(cx.debug_bounds("scheduled-task-close").is_some());
    click_debug_selector(cx, "reactive-Refresh");
    click_debug_selector(cx, "delivery-row-issue");
    assert!(cx.debug_bounds("delivery-section-Body").is_some());
    assert!(cx.debug_bounds("delivery-signature-verified").is_some());
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    assert!(rendered_bounds(cx, "reactive-Back").top() >= scroll.bottom());
    click_debug_selector(cx, "reactive-Back");
    assert!(cx.debug_bounds("delivery-row-issue").is_some());
    click_debug_selector(cx, "reactive-Done");
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    super::super::keys::press(cx, "enter");
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    click_debug_selector(cx, "task-actions-triage");
    click_debug_selector(cx, "reactive-Edit");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("  Afternoon triage  ");
    click_debug_selector(cx, "reactive-Save task");
    workspace.read_with(cx, |ws, cx| {
        let panel = ws.reactive_automations.read(cx);
        use bruhs_models::reactive::{ReactiveChange, ReactiveCommand};
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected the shared task edit to save");
        };
        assert_eq!(automation.subscription.id, "triage");
        assert_eq!(
            automation.subscription.task_title.as_deref(),
            Some("Afternoon triage")
        );
        assert_eq!(automation.subscription.instructions, "Triage issues");
        assert_eq!(automation.agent.name, "Review issues");
    });
    worker.join().unwrap();
}

#[gpui::test]
fn thread_details_editor_picker_only_offers_installed_apps(cx: &mut gpui::TestAppContext) {
    use bruhs_models::logic::editor::{editor_by_id, EditorDefinition, EditorFamily, LaunchStyle};

    // A selection exercises the launch path without opening a real app on the test host.
    static TEST_EDITOR: EditorDefinition = EditorDefinition {
        id: "test-editor",
        label: "Test Editor",
        commands: &[],
        base_args: &[],
        launch_style: LaunchStyle::DirectPath,
        mac_app: None,
        family: EditorFamily::Other,
    };

    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    workspace.update_in(cx, |ws, _, cx| ws.select_thread_by_id(&code, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    let set_installed = |cx: &mut gpui::VisualTestContext, editors| {
        workspace.update_in(cx, |ws, _, cx| {
            ws.details.installed_editors = editors;
            cx.notify();
        });
        cx.run_until_parked();
    };

    set_installed(cx, vec![]);
    assert_rendered_bounds(cx, "thread-details-card");
    assert_no_rendered_bounds(cx, "detail-open-editor");
    assert_no_rendered_bounds(cx, "detail-editor-picker");

    let zed = editor_by_id("zed").unwrap();
    set_installed(cx, vec![zed]);
    assert_rendered_bounds(cx, "detail-open-editor");
    assert_no_rendered_bounds(cx, "detail-editor-picker");
    assert_hover_corners(cx, "detail-open-editor", 8., 8.);

    set_installed(cx, vec![editor_by_id("cursor").unwrap(), zed, &TEST_EDITOR]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.editor_id = None;
        ws.open_project_in_editor_action(&super::super::super::OpenProjectInEditor, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "open-with-zed");
    assert_no_rendered_bounds(cx, "open-with-vscode");
    click_debug_selector(cx, "desktop-modal-close");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| assert!(ws.snapshot(cx).editor_id.is_none()));
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    set_installed(cx, vec![editor_by_id("cursor").unwrap(), zed, &TEST_EDITOR]);
    let primary = rendered_bounds(cx, "detail-open-editor");
    let picker = rendered_bounds(cx, "detail-editor-picker");
    assert!(primary.right() <= picker.left() + px(1.));
    for (selector, left, right) in [
        ("detail-open-editor", px(8.), px(0.)),
        ("detail-editor-picker", px(0.), px(8.)),
    ] {
        assert_hover_radii(
            cx,
            selector,
            gpui::Corners {
                top_left: left,
                bottom_left: left,
                top_right: right,
                bottom_right: right,
            },
        );
    }
    click_debug_selector(cx, "detail-editor-picker");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "detail-editor-picker-option-cursor");
    assert_rendered_bounds(cx, "detail-editor-picker-option-zed");
    assert_no_rendered_bounds(cx, "detail-editor-picker-option-vscode");
    press_key(cx, "end");
    press_key(cx, "escape");
    assert_no_rendered_bounds(cx, "detail-editor-picker-list");
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "detail-editor-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-editor-picker-option-test-editor");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.snapshot(cx).editor_id.as_deref(), Some(TEST_EDITOR.id));
        assert_eq!(
            ws.snapshot(cx).thread_folder_opener.as_deref(),
            Some(TEST_EDITOR.id)
        );
    });
}

#[gpui::test]
fn thread_details_card_shows_aligned_rows_and_opens_linked_side_chats(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    cx.run_until_parked();
    workspace.update_in(cx, |w, _, cx| w.select_thread_by_id(&code, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    assert_no_rendered_bounds(cx, "detail-configure");
    let checkout = rendered_bounds(cx, "detail-environment");
    let add_script = rendered_bounds(cx, "detail-add-script");
    let add_chat = rendered_bounds(cx, "detail-new-side-chat");
    let activity = rendered_bounds(cx, "detail-activity");
    assert!(checkout.top() < add_script.top());
    assert!(add_script.top() < add_chat.top());
    assert!(add_chat.top() < activity.top());
    assert_no_rendered_bounds(cx, "Side chats");
    assert_no_rendered_bounds(cx, "measure-thread-usage");
    workspace.update_in(cx, |w, _, cx| {
        w.active_thread().unwrap().chat.update(cx, |chat, _| {
            chat.import_context = Some("Frozen project context".to_owned())
        });
    });
    click_debug_selector(cx, "detail-new-side-chat");
    cx.run_until_parked();
    let child = workspace.update_in(cx, |w, _, cx| {
        let id = w.active_thread_id.clone().unwrap();
        assert_ne!(id, code);
        let restored: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(w.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(restored.thread_origins[&id].parent(), code);
        let child = restored
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .unwrap();
        assert_eq!(
            child.import_context.as_deref(),
            Some("Frozen project context")
        );
        assert!(child.session_id.is_none());
        id
    });
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-parent");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "Side chats");
    workspace.update_in(cx, |w, _, cx| {
        assert_eq!(w.active_thread_id.as_ref(), Some(&code));
        w.delete_thread_by_id(&code, cx);
        assert!(w.threads.iter().any(|thread| thread.id == child));
        assert!(!w.snapshot(cx).thread_origins.contains_key(&child));
    });
}

#[gpui::test]
fn agenda_peel_matches_desktop_all_day_event_and_reopens_notes(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    let state = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    click_debug_selector(cx, "desktop-sidebar-apps-trigger");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-nav-agenda");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-page");
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.node("calendar-month").is_some());
    for (key, selector) in [
        ("agenda-calendar", "desktop-sidebar-primary-tab"),
        ("agenda-meetings", "desktop-sidebar-secondary-tab"),
        ("agenda-new", "desktop-calendar-new-event"),
    ] {
        let base = rendered_bounds(cx, selector);
        let view = ui.node(key).unwrap().bounds;
        let dx = (view.x + view.width * 0.5 - f64::from(f32::from(base.center().x))).abs();
        let dy = (view.y + view.height * 0.5 - f64::from(f32::from(base.center().y))).abs();
        assert!(dx <= 5. && dy <= 3., "{key} {base:?} vs {view:?}");
    }
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.active_view, AppView::Calendar);
        ws.open_event_create(Some(dt(2028, 2, 29, 9, 15)), window, cx);
        ws.event_create_title_input
            .update(cx, |i, cx| i.set_value("Leap day 🍊", window, cx));
        ws.event_create_notes_input
            .update(cx, |i, cx| i.set_value("Plan", window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    for selector in [
        "desktop-event-create-all-day",
        "desktop-event-color-select",
        "desktop-event-color-option-pandan",
        "desktop-event-create-submit",
    ] {
        click_debug_selector(cx, selector);
        cx.run_until_parked();
    }
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let event = reference
        .calendar_events
        .iter()
        .find(|a| a.title == "Leap day 🍊")
        .unwrap();
    assert!(event.all_day);
    assert_eq!(event.color.as_deref(), Some("pandan"));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Leap day 🍊".into())));
    assert!(ui.input("agenda-body", Input::Edit("Plan".into())));
    assert!(ui.input("event-start", Input::Edit("2028-02-29T09:15".into())));
    assert!(ui.input("event-all-day", Input::Activate));
    if cfg!(target_os = "macos") {
        let index = bruhs_ui::calendar::EVENT_COLOR_OPTIONS
            .iter()
            .position(|&(id, _)| id == "pandan")
            .unwrap();
        assert!(ui.input("event-color-select", Input::Activate));
        assert_eq!(ui.take_focus(), Some("event-color-options"));
        assert!(ui.input(
            "event-color-options",
            Input::Open(u64::try_from(index).unwrap())
        ));
        assert_eq!(ui.take_focus(), Some("event-color-select"));
        assert_eq!(
            ui.node("event-color-select")
                .unwrap()
                .control
                .accessibility_label(),
            Some("Event color, Pandan")
        );
    } else {
        assert!(ui.input("pandan", Input::Activate));
    }
    for key in ["agenda-save", "calendar-day"] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    click_debug_selector(cx, "desktop-calendar-scheduling");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-scheduling-scroll");
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_none());
    click_debug_selector(cx, "desktop-sidebar-secondary-tab");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert_eq!(ws.active_view, AppView::Meetings));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Roadmap".into())));
    assert!(ui.input("agenda-body", Input::Edit("🍊\nRetain me".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    drop(ui);
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert!(saved.calendar_rail_hidden);
    assert_eq!(saved.meeting_notes.len(), state.meeting_notes.len() + 1);
    assert_eq!(saved.meeting_notes[0].title, "Roadmap");
    assert_eq!(saved.meeting_notes[0].body, "🍊\nRetain me");
    assert_eq!(saved.calendar_events.len(), state.calendar_events.len() + 1);
    let mut actual = saved
        .calendar_events
        .into_iter()
        .find(|a| a.title == event.title)
        .unwrap();
    assert!(!actual.id.is_empty());
    actual.id.clone_from(&event.id);
    assert_eq!(
        serde_json::to_value(actual).unwrap(),
        serde_json::to_value(event).unwrap()
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn sidebar_footer_peel_navigation_and_copy_round_trip(cx: &mut gpui::TestAppContext) {
    use crate::views::chat::ChatWidth;
    use peel::{Input, Session};

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    let state = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    for (key, selector) in [
        ("apps", "desktop-sidebar-apps-trigger"),
        ("usage", "desktop-sidebar-nav-usage"),
        ("settings", "desktop-sidebar-nav-settings"),
    ] {
        let base = rendered_bounds(cx, selector);
        let view = ui.node(key).unwrap().bounds;
        for (a, b) in [
            (view.x, base.left()),
            (view.y, base.top()),
            (view.width, base.size.width),
            (view.height, base.size.height),
        ] {
            assert!(
                (a - f64::from(f32::from(b))).abs() <= 1.,
                "{key} {base:?} vs {view:?}"
            );
        }
    }
    for (id, selector, app) in [
        (1, "desktop-sidebar-nav-tasks", AppView::Tasks),
        (0, "desktop-sidebar-nav-chat", AppView::Chat),
    ] {
        click_debug_selector(cx, "desktop-sidebar-apps-trigger");
        cx.run_until_parked();
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| assert_eq!(ws.active_view, app));
        assert_rendered_bounds(cx, "desktop-workspace-sidebar");
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(id)));
        assert!(ui.node("apps").is_some());
        assert_eq!(ui.node("draft").is_some(), id == 0);
        if id == 1 {
            click_debug_selector(cx, "desktop-project-new");
            cx.run_until_parked();
            assert!(ui.input("task-new-project", Input::Activate));
            click_debug_selector(cx, "desktop-task-open-create");
            cx.run_until_parked();
            workspace.update_in(cx, |ws, window, cx| {
                assert!(ws.task_create_project_id.is_some());
                assert_eq!(ws.task_create_project_id, ws.selected_project_id);
                ws.task_create_title_input
                    .update(cx, |field, cx| field.set_value("Check copy 🍊", window, cx));
                cx.notify();
            });
            cx.run_until_parked();
            click_debug_selector(cx, "desktop-task-create-submit");
            cx.run_until_parked();
            assert!(ui.input("task-new", Input::Activate));
            assert!(ui.input("task-title", Input::Edit("Check copy 🍊".into())));
            assert!(ui.input("task-create", Input::Activate));
            assert!(ui.input(
                "task-list",
                Input::Check(u64::try_from(state.work_items.len()).unwrap(), true)
            ));
            click_debug_selector(cx, "desktop-task-view-board");
            cx.run_until_parked();
            assert_rendered_bounds(cx, "desktop-task-board");
            assert!(ui.input("task-mode-board", Input::Activate));
            assert!(ui.node("task-list").is_none());
            let peel::Control::List { rows, .. } = &ui.node("board-done").unwrap().control else {
                panic!("expected Done column")
            };
            assert!(rows
                .items()
                .iter()
                .any(|item| item.label.as_ref() == "Check copy 🍊"));
        }
    }
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("width-wide", Input::Activate));
    drop(ui);
    let saved = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.chat_width, Some(ChatWidth::Wide));
    assert_eq!(
        saved.task_view_mode,
        Some(bruhs_models::TaskViewMode::Board)
    );
    assert_eq!(saved.work_items.len(), state.work_items.len() + 1);
    let item = saved.work_items.last().unwrap();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(saved.projects.len(), state.projects.len() + 1);
    let project = saved.projects.last().unwrap();
    let baseline = reference.projects.last().unwrap();
    assert_eq!(project.name, baseline.name);
    assert_eq!(saved.selected_project_id.as_ref(), Some(&project.id));
    assert_eq!(item.project_id.as_ref(), Some(&project.id));
    let expected = reference.work_items.last().unwrap();
    assert_eq!(expected.project_id.as_ref(), Some(&baseline.id));
    assert_eq!(item.title, expected.title);
    assert_eq!(item.priority, expected.priority);
    assert_eq!(item.title, "Check copy 🍊");
    assert_eq!(item.status, DesktopWorkItemStatus::Done);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[gpui::test]
fn inline_details_peel_matches_shipping_widths_and_restores_the_saved_choice(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::chat::ChatWidth;
    use peel::{Input, Session};

    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    for (preset, threshold) in [
        (ChatWidth::Comfortable, Some(1608.)),
        (ChatWidth::Wide, Some(2024.)),
        (ChatWidth::Full, None),
    ] {
        let state = workspace.update_in(cx, |ws, _, cx| {
            ws.select_thread_by_id(&general, cx);
            ws.details.hidden_inline.clear();
            ws.chat_width = preset;
            ws.stamp_run_prefs_on_threads(cx);
            ws.snapshot(cx)
        });
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("desktop.json");
        let copy = dir.path().join("peel.json");
        super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
        let original = std::fs::read(&source).unwrap();
        let mut ui = Session::new(
            bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
            1280.,
            900.,
        );
        let width = threshold.unwrap_or(2240.);
        for w in [1280., width - 1., width, width + 100.] {
            cx.simulate_resize(gpui::size(px(w), px(900.)));
            cx.run_until_parked();
            ui.resize(f64::from(w), 900.);
            let reference = cx.debug_bounds("thread-details-card");
            let panel = ui.backgrounds().iter().find(|b| b.bounds.width == 280.);
            assert_eq!(
                reference.is_some(),
                threshold.is_some_and(|t| w >= t),
                "desktop {preset:?} width {w}"
            );
            assert_eq!(
                panel.is_some(),
                reference.is_some(),
                "Peel {preset:?} width {w}"
            );
            if let (Some(panel), Some(reference)) = (panel, reference) {
                assert_eq!(panel.bounds.x, f64::from(f32::from(reference.left())));
                assert_eq!(panel.bounds.y, f64::from(f32::from(reference.top())));
                assert_eq!(
                    panel.bounds.width,
                    f64::from(f32::from(reference.size.width))
                );
                assert_eq!(
                    panel.bounds.height + 41.,
                    f64::from(f32::from(reference.size.height))
                );
            }
        }
        if threshold.is_some() {
            let before = ui.node("draft").unwrap().bounds;
            let desktop = rendered_bounds(cx, "desktop-composer");
            click_debug_selector(cx, "desktop-thread-details-toggle");
            cx.run_until_parked();
            assert!(ui.input("details-toggle", Input::Activate));
            assert_no_rendered_bounds(cx, "thread-details-card");
            assert!(ui.node("detail-new-side-chat").is_none());
            assert_eq!(ui.node("draft").unwrap().bounds, before);
            assert_eq!(rendered_bounds(cx, "desktop-composer"), desktop);
            workspace.update_in(cx, |ws, _, cx| ws.select_thread_by_id(&code, cx));
            cx.run_until_parked();
            assert!(ui.input("threads", Input::Open(1)));
            assert_rendered_bounds(cx, "thread-details-card");
            assert!(ui.node("detail-new-side-chat").is_some());
            drop(ui);
            let saved = super::super::super::load_desktop_state_from_path(&copy)
                .unwrap()
                .unwrap();
            let expected = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
            assert_eq!(
                saved.hidden_inline_thread_details,
                expected.hidden_inline_thread_details
            );
            assert!(saved.hidden_inline_thread_details.contains(&general));
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
    }
}

#[gpui::test]
fn thread_details_preserves_each_threads_inline_choice_on_resize(cx: &mut gpui::TestAppContext) {
    use gpui::{size, MouseButton, MouseDownEvent};
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    cx.simulate_resize(size(px(1720.), px(920.)));
    cx.run_until_parked();
    let card = rendered_bounds(cx, "thread-details-card");
    let header = rendered_bounds(cx, "desktop-workspace-navigation");
    let composer = rendered_bounds(cx, "desktop-composer");
    assert!(
        card.top() >= header.bottom() && card.right() <= header.right() + px(1.),
        "card {card:?} should sit beneath the right-aligned header {header:?}"
    );
    assert!(card.left() > composer.right());
    cx.simulate_event(MouseDownEvent {
        position: card.center(),
        button: MouseButton::Right,
        modifiers: Default::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-menu");
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    assert_eq!(rendered_bounds(cx, "desktop-composer"), composer);
    workspace.update_in(cx, |w, _, cx| {
        assert!(w
            .snapshot(cx)
            .hidden_inline_thread_details
            .contains(&general));
        w.select_thread_by_id(&code, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    cx.simulate_resize(size(px(820.), px(640.)));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
}

#[gpui::test]
fn thread_details_popover_preserves_chat_layout_at_each_chat_width(cx: &mut gpui::TestAppContext) {
    use crate::views::chat::{ChatWidth, Message};

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |w, _, cx| {
        w.active_thread().unwrap().chat.update(cx, |chat, cx| {
            chat.messages = vec![Message::user("Check the chat layout")];
            cx.notify();
        });
    });
    let chat_bounds = |cx: &mut gpui::VisualTestContext| {
        [
            "desktop-chat-transcript",
            "desktop-user-message-0",
            "desktop-composer",
        ]
        .map(|selector| rendered_bounds(cx, selector))
    };
    for (width, chat_width) in [
        (1280., ChatWidth::Comfortable),
        (1720., ChatWidth::Wide),
        (2120., ChatWidth::Full),
    ] {
        workspace.update_in(cx, |w, _, cx| {
            w.chat_width = chat_width;
            w.stamp_run_prefs_on_threads(cx);
        });
        cx.simulate_resize(gpui::size(px(width), px(850.)));
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "thread-details-card");
        let before = chat_bounds(cx);
        click_debug_selector(cx, "desktop-thread-details-toggle");
        assert_rendered_bounds(cx, "thread-details-card");
        assert_eq!(chat_bounds(cx), before, "{chat_width:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "thread-details-card");
        assert_eq!(chat_bounds(cx), before, "{chat_width:?}");
    }
}

#[gpui::test]
fn thread_details_measures_the_selected_checkout(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    let folder = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(folder.path().join("fixture"), [1; 4096]).unwrap();
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    workspace.update_in(cx, |w, _, cx| {
        w.select_thread_by_id(&code, cx);
        w.active_thread().unwrap().chat.update(cx, |chat, _| {
            chat.worktree_path = Some(folder.path().to_string_lossy().into_owned());
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-activity");
    cx.run_until_parked();
    click_debug_selector(cx, "measure-thread-usage");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "detail-resource-sample");
    workspace.update_in(cx, |w, _, cx| {
        let (id, _, result) = w.details.last_measurement().unwrap();
        assert_eq!(id, &code);
        assert!(result.contains("No active local CLI") && result.contains("Checkout size:"));
        w.select_thread_by_id(&general, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "detail-resource-sample");
}

#[test]
fn thread_details_defaults_and_explicit_effort_preferences_load_from_older_files() {
    use super::super::super::appearance::DeviceAppearance;
    let old: DeviceAppearance =
        serde_json::from_value(serde_json::json!({"effort_label":false})).unwrap();
    assert!(!old.effort_label);
    let details = serde_json::to_value(old.thread_details).unwrap();
    assert_eq!(details.as_object().unwrap().len(), 13);
    assert_eq!(details["resources"], true);
    assert_eq!(
        details
            .as_object()
            .unwrap()
            .values()
            .filter(|value| value.as_bool() == Some(true))
            .count(),
        11
    );
    assert_eq!(details["usage"], false);
    assert_eq!(details["context"], false);
    assert!(DeviceAppearance::default().effort_label);
}
