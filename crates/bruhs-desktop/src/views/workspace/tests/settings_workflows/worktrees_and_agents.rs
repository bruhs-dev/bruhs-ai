use super::*;

#[gpui::test]
fn settings_worktree_folder_opens_from_the_path_and_copies_separately(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let path = "/tmp/long parent folder/example/worktrees";
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::super::SettingsSection::Worktrees;
        ws.worktree_location = Some(path.into());
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-project-defaults-scope");
    let picker = rendered_bounds(cx, "settings-browse-worktree-location");
    let copy = rendered_bounds(cx, "settings-copy-worktree-location");
    assert!(picker.size.width > px(180.) && picker.right() <= copy.left());
    click_debug_selector(cx, "settings-copy-worktree-location");
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(path));
    assert!(!cx.did_prompt_for_paths());
    click_debug_selector(cx, "settings-browse-worktree-location");
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert!(!ws.location_busy);
        assert_eq!(
            ws.worktree_location.as_deref(),
            Some(std::path::Path::new(path))
        );
    });
}

#[gpui::test]
fn settings_environments_search_opens_ssh_setup_and_cancel_keeps_saved_preferences(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(960.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.environment_sharing.load_balancing_enabled = true;
        ws.environment_sharing.pull_request_sharing = true;
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("add remote environment", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, SettingsSection::Environments);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-toggle-load-balancing");
    assert_no_rendered_bounds(cx, "settings-toggle-pr-sharing");
    assert_rendered_bounds(cx, "settings-toggle-share-favorites");
    click_debug_selector(cx, "environment-add");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-environment-editor");
    assert_no_rendered_bounds(cx, "environment-add");
    click_debug_selector(cx, "environment-cancel");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "environment-add");
    assert_no_rendered_bounds(cx, "settings-environment-editor");
    workspace.read_with(cx, |ws, cx| {
        let prefs = ws.snapshot(cx).environment_sharing;
        assert!(prefs.load_balancing_enabled && prefs.pull_request_sharing);
    });
    click_debug_selector(cx, "environment-sharing");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_section, SettingsSection::Access)
    });
}

#[gpui::test]
fn worktree_cleanup_inherits_project_rules_and_reveals_advanced_search_results(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::coordination::worktree::KeepWhen;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.cleanup_deleted_worktrees = true;
        ws.cleanup_keep_when = KeepWhen::AnyLocalFiles;
        ws.open_settings(&OpenSettings, window, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Worktrees, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-cleanup-deleted");
    click_debug_selector(cx, "settings-worktree-cleanup-mode");
    click_debug_selector(cx, "settings-worktree-cleanup-mode-option-custom");
    assert_rendered_bounds(cx, "settings-cleanup-deleted");
    assert_no_rendered_bounds(cx, "settings-worktree-keep-when");
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::AnyLocalFiles)
        );
        ws.settings_search
            .update(cx, |field, cx| field.set_value("ignored .env", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-keep-when");
    click_debug_selector(cx, "settings-worktree-keep-when-option-tracked-changes");
    workspace.update_in(cx, |ws, window, cx| {
        let state: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(ws.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(state.cleanup_keep_when, KeepWhen::AnyLocalFiles);
        assert_eq!(
            state.project_defaults["/tmp/alpha"].cleanup_keep_when,
            Some(KeepWhen::TrackedChanges)
        );
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::TrackedChanges)
        );
        ws.select_settings_option("settings-worktree-cleanup-mode", "off", window, cx);
        assert!(!ws.cleanup_rules("/tmp/alpha").0);
        ws.select_settings_option("settings-worktree-cleanup-mode", "inherit", window, cx);
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::AnyLocalFiles)
        );
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
        // An older version saved only a per-project boolean. Turning the
        // deletion trigger off must leave the project in custom mode.
        ws.project_defaults.insert(
            "/tmp/alpha".into(),
            serde_json::from_value(serde_json::json!({"cleanup_deleted_worktrees": true})).unwrap(),
        );
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("thread deletion", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-cleanup-deleted");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(
            ws.project_defaults["/tmp/alpha"].cleanup_mode,
            Some(super::super::super::worktree_storage::CleanupMode::Custom)
        );
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (false, KeepWhen::AnyLocalFiles)
        );
        assert!(ws.cleanup_deleted_worktrees);
    });
    assert_rendered_bounds(cx, "worktree-cleanup-advanced");
}

#[gpui::test]
fn branch_naming_edits_follow_project_scope_and_reset_to_the_inherited_field(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::branch_naming::{Mode, Naming};
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1100.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("git worktree prefix", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-branch-naming");
    click_debug_selector(cx, "settings-branch-naming-option-custom");
    assert_rendered_bounds(cx, "branch-instructions-editor");
    workspace.update_in(cx, |ws, w, cx| {
        ws.branch_instructions_input
            .update(cx, |field, cx| field.focus(w, cx))
    });
    cx.simulate_input("  Keep the issue ID.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Use team/.  ");
    workspace.update_in(cx, |ws, win, cx| {
        assert_eq!(ws.effective_branch_naming("/tmp/alpha").instructions, "");
        ws.select_settings_option("settings-project-defaults-scope", "", win, cx);
        let project = ws.effective_branch_naming("/tmp/alpha");
        assert_eq!(project.mode, Mode::Custom);
        assert_eq!(project.instructions, "Keep the issue ID.\nUse team/.");
        assert_eq!(ws.branch_naming, Naming::default());
        assert_eq!(
            ws.threads
                .iter()
                .find(|t| t.id == code)
                .unwrap()
                .chat
                .read(cx)
                .branch_naming,
            project
        );
        let restored: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(ws.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(
            restored.project_defaults["/tmp/alpha"].branch_mode,
            Some(Mode::Custom)
        );
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", win, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("rules for branch names", win, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, win, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "reset-branch-instructions");
    click_debug_selector(cx, "reset-branch-naming");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.effective_branch_naming("/tmp/alpha"), Naming::default());
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
    });
}

#[gpui::test]
fn source_writer_search_reveals_the_model_and_keeps_the_controls_together(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::delivery::{
        DeliveryOverrides, DeliveryPreferences, MergeMethod, WriterModel, WritingStyle,
    };
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(790.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::super::SettingsSection::SourceControl;
        let model = WriterModel::Separate {
            options: Default::default(),
            model: "claude-haiku-4-5".into(),
        };
        ws.delivery_preferences.catalog = WriterCatalog::saved_model_metadata();
        ws.set_delivery_preferences_for_test(DeliveryPreferences {
            review_guides_enabled: false,
            review_guide_model: Default::default(),
            review_guide_instructions: String::new(),
            merge_method: MergeMethod::Squash,
            follow_templates: true,
            remove_agent_credits: false,
            writer_model: model.clone(),
            writing_style: WritingStyle::Custom,
            writer_instructions: "Keep issue IDs.".into(),
            overrides: DeliveryOverrides {
                writer_model: Some(model),
                ..Default::default()
            },
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "writer-instructions-editor");
    assert_no_rendered_bounds(cx, "settings-writer-model");
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("commit message model", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    let picker = rendered_bounds(cx, "settings-writer-model");
    let toggle = rendered_bounds(cx, "settings-writer-model-switch");
    assert!(picker.right() <= toggle.left());
    assert!(picker.top() < toggle.bottom() && toggle.top() < picker.bottom());
    click_debug_selector(cx, "settings-writer-options");
    assert_rendered_bounds(cx, "settings-writer-options-option-thinking=on-check");
    assert_rendered_bounds(cx, "settings-writer-options-option-thinking=off");
    assert_no_rendered_bounds(cx, "settings-writer-options-option-effort=low");
    cx.simulate_keystrokes("escape");
    click_debug_selector(cx, "settings-writer-model");
    assert_rendered_bounds(cx, "settings-writer-model-option-claude-haiku-4-5");
    assert_rendered_bounds(cx, "settings-writer-model-option-gpt-6-luna");
}

#[gpui::test]
fn review_guide_preferences_reveal_the_agent_and_its_instructions(cx: &mut gpui::TestAppContext) {
    use bruhs_models::delivery::{DeliveryPreferences, GuideModel};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(790.)));
    let prefs: DeliveryPreferences = serde_json::from_value(serde_json::json!({
        "merge_method":"squash","follow_templates":true,"overrides":{}
    }))
    .unwrap();
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::super::SettingsSection::SourceControl;
        ws.delivery_preferences.catalog = WriterCatalog::saved_model_metadata();
        ws.set_delivery_preferences_for_test(prefs.clone());
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "review-guide-instructions-editor");
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value("review checklist", w, cx));
        ws.refresh_settings_search(cx);
        assert!(!ws.settings_search_results.is_empty());
        ws.open_settings_hit(0, w, cx);
        assert!(ws.settings_search_anchor.is_some());
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "review-guide-instructions-editor");
    workspace.update_in(cx, |ws, _, cx| {
        ws.set_delivery_preferences_for_test(DeliveryPreferences {
            review_guides_enabled: true,
            review_guide_instructions: "Explain interfaces first.".into(),
            review_guide_model: GuideModel::Separate {
                options: Default::default(),
                model: "claude-haiku-4-5".into(),
            },
            ..prefs
        });
        cx.notify();
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Review guide model", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-guide-model-switch");
    click_debug_selector(cx, "settings-guide-options");
    assert_rendered_bounds(cx, "settings-guide-options-option-thinking=on-check");
    cx.simulate_keystrokes("escape");
    click_debug_selector(cx, "settings-guide-model");
    assert_rendered_bounds(cx, "settings-guide-model-option-claude-haiku-4-5");
    assert_rendered_bounds(cx, "settings-guide-model-option-gpt-6-luna");
}

#[gpui::test]
fn forking_a_reply_freezes_its_history_and_uses_project_title_settings(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::chat::{ChatViewEvent, Message, TurnState};
    let (workspace, cx, _, parent_id) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let reply = |text: &str| {
        let mut message = Message::assistant_streaming(1, None);
        message.state = TurnState::Finished;
        message.content = text.to_owned().into();
        message
    };
    workspace.update_in(cx, |ws, _, cx| {
        ws.select_thread_by_id(&parent_id, cx);
        ws.settings_project_scope = "/tmp/alpha".into();
        ws.choose_title_model("local", cx);
        let chat = ws.active_thread().unwrap().chat.clone();
        chat.update(cx, |view, cx| {
            let mut assistant = reply("Use hourly weather tiles.");
            assistant.thinking = "Private scratchpad".into();
            view.messages = vec![
                Message::user("Render rainfall"),
                assistant,
                Message::user("Later conversation"),
            ];
            view.session_id = Some("parent-only".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-fork-from-reply-1");
    cx.run_until_parked();
    let child_id = workspace.update_in(cx, |ws, _, cx| {
        let child = ws.active_thread().unwrap();
        assert_ne!(child.id, parent_id);
        let view = child.chat.read(cx);
        assert!(view.session_id.is_none());
        assert_eq!(view.thread_title, "Alpha session fork");
        assert_eq!(view.text_generation_model, "local");
        let source = view.fork.as_ref().unwrap().title_source(None);
        assert_eq!(
            source.history,
            "USER:\nRender rainfall\n\nASSISTANT:\nUse hourly weather tiles."
        );
        let saved: PersistedThread =
            serde_json::from_slice(&serde_json::to_vec(&child.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(
            saved.fork.unwrap().title_source(None).history,
            source.history
        );
        let child_id = child.id.clone();
        let chat = child.chat.clone();
        chat.update(cx, |view, cx| {
            view.messages = vec![Message::user("Add a legend"), reply("Use five ranges.")];
            cx.emit(ChatViewEvent::TurnStarted {
                model_id: view.model_id.clone(),
                branch: None,
            });
        });
        child_id
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).thread_title,
            "Add a legend"
        )
    });
    click_debug_selector(cx, "desktop-fork-from-reply-1");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        let view = ws.active_thread().unwrap().chat.read(cx);
        let source = view.fork.as_ref().unwrap().title_source(None);
        assert_eq!(source.title, "Add a legend");
        assert!(source.history.contains("Render rainfall"));
        assert!(source.history.ends_with("ASSISTANT:\nUse five ranges."));
        let context = view.conversation_context(&[]).unwrap();
        assert!(context.contains("Render rainfall") && context.contains("Add a legend"));
        assert!(!context.contains("Later conversation"));
    });
    click_debug_selector(cx, "open-fork-source");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(child_id.as_str()))
    });
}

#[gpui::test]
fn scheduled_model_picker_shares_favorites_and_saves_the_host_model(cx: &mut gpui::TestAppContext) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let base = format!("http://{address}");
    let server = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            if request.trim() == "stop" {
                break;
            }
            assert_eq!(
                request.trim(),
                "GET /api/reactive/task-models?path=%2Frepo HTTP/1.1"
            );
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = r#"{"models":[{"id":"codex/lab","label":"Nightly Lab","provider":"codex","options":[]}]}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (workspace, cx, panel) = scheduled_task_workspace_with(
        cx,
        bruhs_models::reactive::SourceKind::Schedule { every_ms: 60000 },
        |snapshot| snapshot.agents[0].model = "cursor/legacy".into(),
    );
    panel.update(cx, |p, _| {
        p.set_delivery_test_client(crate::server_client::ServerClient::new(&base, &base).unwrap())
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let model = rendered_bounds(cx, "task-model");
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), scroll.center().y - model.center().y)),
        ..Default::default()
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-model");
    cx.run_until_parked();
    click_debug_selector(cx, "task-model-star-codex/lab");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.favorite_models.contains("codex/lab"))
    });
    click_debug_selector(cx, "task-model-tab-favorites");
    assert_no_rendered_bounds(cx, "task-model-tab-cursor");
    click_debug_selector(cx, "task-model-option-codex/lab");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(),
        Some(bruhs_models::reactive::ReactiveCommand::Apply { change: bruhs_models::reactive::ReactiveChange::SaveAutomation { automation } }) if automation.agent.model == "codex/lab")));
    writeln!(std::net::TcpStream::connect(address).unwrap(), "stop").unwrap();
    server.join().unwrap();
}

#[gpui::test]
fn scheduled_webhook_url_copies_and_rotates_after_confirmation(cx: &mut gpui::TestAppContext) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let mut url_requests = [("GET", "first"), ("POST", "second")].into_iter();
        let mut catalog_read = false;
        while !catalog_read || url_requests.len() != 0 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = if request.trim() == "GET /api/reactive/task-models?path=%2Frepo HTTP/1.1" {
                catalog_read = true;
                r#"{"models":[]}"#.to_owned()
            } else {
                let (method, token) = url_requests.next().expect("expected a webhook URL request");
                assert_eq!(
                    request.trim(),
                    format!("{method} /api/reactive/tasks/task/webhook-url HTTP/1.1")
                );
                if method == "POST" {
                    let mut previous = [0; 7];
                    reader.read_exact(&mut previous).unwrap();
                    assert_eq!(&previous, br#""first""#);
                }
                serde_json::to_string(token).unwrap()
            };
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (_, cx, panel) =
        scheduled_task_workspace_with(cx, bruhs_models::reactive::SourceKind::Webhook, |s| {
            s.can_address_task_webhooks = true
        });
    panel.update(cx, |panel, _| {
        panel.set_delivery_test_client(
            crate::server_client::ServerClient::new(&base, &base).unwrap(),
        )
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let copy = |cx: &mut gpui::VisualTestContext| {
        click_debug_selector(cx, "copy-task-webhook-url");
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    };
    let url = format!("{base}/api/reactive/task-hooks/task");
    for width in [820., 1040.] {
        cx.simulate_resize(gpui::size(px(width), px(820.)));
        cx.run_until_parked();
        let field = rendered_bounds(cx, "task-webhook-url-field");
        let copy_button = rendered_bounds(cx, "copy-task-webhook-url");
        let rotate_button = rendered_bounds(cx, "rotate-task-webhook-url");
        assert!(field.size.width > px(120.));
        assert!(field.right() < copy_button.left() && copy_button.right() < rotate_button.left());
    }
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    for _ in 0..10 {
        let row = rendered_bounds(cx, "copy-task-webhook-url");
        if scroll.contains(&row.center()) {
            break;
        }
        cx.simulate_event(gpui::ScrollEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-100.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    let field = rendered_bounds(cx, "task-webhook-url-field");
    assert!(
        scroll.contains(&field.center()),
        "field {field:?} must be inside {scroll:?}"
    );
    click_debug_selector(cx, "task-webhook-url-field");
    cx.simulate_input("replacement");
    cx.simulate_keystrokes("cmd-c");
    let selected = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(selected, Some(format!("{url}/first")));
    assert_eq!(copy(cx), format!("{url}/first"));
    click_debug_selector(cx, "rotate-task-webhook-url");
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_eq!(copy(cx), format!("{url}/first"));
    click_debug_selector(cx, "rotate-task-webhook-url");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    assert_eq!(copy(cx), format!("{url}/second"));
    worker.join().unwrap();
}
