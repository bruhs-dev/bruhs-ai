use super::*;

#[gpui::test]
fn settings_restores_an_archived_thread_and_draft_after_restart(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, id, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let chat = workspace.active_thread().unwrap().chat.clone();
        chat.update(cx, |chat, cx| {
            chat.set_composer_draft("Unsent thought".into(), window, cx)
        });
    });
    open_thread_menu_by_pointer(cx, &id);
    click_debug_selector(cx, "desktop-thread-menu-archive");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, window, cx| {
        let bytes = serde_json::to_vec(&workspace.snapshot(cx)).unwrap();
        let saved = super::super::decode_desktop_state(&bytes).unwrap();
        assert!(saved.threads.iter().all(|thread| thread.id != id));
        assert_eq!(saved.archived_threads.len(), 1);
        workspace.archived_threads = saved
            .archived_threads
            .into_iter()
            .map(|record| super::super::archive::ArchivedThread::Stored(Box::new(record)))
            .collect();
        workspace.open_settings(&super::super::OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Archived, cx);
    });
    cx.run_until_parked();
    click_debug_selector(
        cx,
        Box::leak(format!("settings-restore-thread-{id}").into_boxed_str()),
    );
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _, cx| {
        let thread = workspace
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .unwrap();
        assert_eq!(
            thread.chat.read(cx).input_state.read(cx).value().as_str(),
            "Unsent thought"
        );
        assert!(workspace.snapshot(cx).archived_threads.is_empty());
    });
}

#[gpui::test]
fn saved_send_shortcut_controls_newlines_and_sending(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, id, _) = thread_menu_workspace(cx);
    let chat = workspace.update_in(cx, |workspace, window, cx| {
        workspace.send_shortcut = super::super::SendShortcut::ModEnterMultiline;
        workspace.stamp_run_prefs_on_threads(cx);
        assert_eq!(
            workspace.snapshot(cx).send_shortcut.as_deref(),
            Some("mod-enter-multiline")
        );
        let chat = workspace.active_thread().unwrap().chat.clone();
        chat.update(cx, |chat, cx| {
            chat.set_composer_draft("first\nsecond".into(), window, cx);
            chat.is_streaming = true;
            chat.focus_composer(window, cx);
        });
        chat
    });
    cx.run_until_parked();
    press_key(cx, "enter");
    chat.update_in(cx, |chat, _, cx| {
        assert_eq!(
            chat.input_state.read(cx).value().as_str(),
            "first\nsecond\n"
        );
        assert!(chat.prompt_queue.for_thread(&id).is_empty());
    });
    press_key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        },
    );
    chat.update_in(cx, |chat, window, cx| {
        assert_eq!(chat.prompt_queue.for_thread(&id).len(), 1);
        chat.set_composer_draft("one line".into(), window, cx);
    });
    press_key(cx, "enter");
    chat.update_in(cx, |chat, _, _| {
        assert_eq!(chat.prompt_queue.for_thread(&id).len(), 2)
    });
}

#[gpui::test]
fn settings_records_a_dictation_shortcut_and_applies_the_voice_model_to_chats(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&super::super::OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Voice, cx);
        workspace.select_settings_option("settings-voice-model", "large_v3_turbo", window, cx);
        workspace.select_settings_option("settings-voice-language", "fr", window, cx);
        let snapshot = workspace.snapshot(cx);
        let launcher: bruhs_desktop::capture_preferences::Preferences =
            serde_json::from_slice(&serde_json::to_vec(&snapshot).unwrap()).unwrap();
        assert_eq!(launcher.dictation_prefs, snapshot.dictation_prefs);
        assert_eq!(launcher.snapshots, snapshot.snapshots);
        let saved = snapshot.dictation_prefs.unwrap();
        assert_eq!(saved.model, bruhs_models::WhisperModel::LargeV3Turbo);
        assert_eq!(saved.options().language.as_deref(), Some("fr"));
        for thread in &workspace.threads {
            assert_eq!(thread.chat.read(cx).dictation_prefs, saved);
        }
    });
    cx.run_until_parked();
    click_debug_selector(cx, "voice-edit-shortcut");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.settings_section, super::super::SettingsSection::Keyboard);
        assert_eq!(
            ws.keybinding_filter.read(cx).value().as_ref(),
            "Start dictation"
        );
    });
    assert_no_rendered_bounds(cx, "shortcut-options-voice.dictate");
    assert_rendered_bounds(cx, "desktop-record-shortcut");
    press_key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-alt-v"
        } else {
            "ctrl-alt-v"
        },
    );
    cx.run_until_parked();
    click_debug_selector(cx, "keybinding-edit-save");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _, cx| {
        let snapshot = workspace.snapshot(cx);
        let launcher: bruhs_desktop::capture_preferences::Preferences =
            serde_json::from_slice(&serde_json::to_vec(&snapshot).unwrap()).unwrap();
        assert_eq!(launcher.keybindings, snapshot.keybindings);
        assert_eq!(launcher.keybinding_schema, snapshot.keybinding_schema);
        let rule = launcher
            .keybindings
            .into_iter()
            .find(|rule| rule.command == "voice.dictate")
            .unwrap();
        assert_eq!(rule.key, "mod+alt+v");
        assert!(workspace.settings_visible());
    });
}

#[gpui::test]
fn shortcut_chips_filter_record_and_cancel(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&super::super::OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Keyboard, cx);
    });
    for query in [
        super::super::keybindings_ui::shortcut_label("mod+k"),
        if cfg!(target_os = "macos") {
            "Cmd+K".into()
        } else {
            "Ctrl+K".into()
        },
    ] {
        workspace.update_in(cx, |ws, w, cx| {
            ws.keybinding_filter
                .update(cx, |f, cx| f.set_value(query, w, cx))
        });
        cx.run_until_parked();
        assert_rendered_bounds(cx, "shortcut-key-0");
    }
    click_debug_selector(cx, "shortcut-key-0");
    cx.run_until_parked();
    press_key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        },
    );
    cx.run_until_parked();
    assert_rendered_bounds(cx, "shortcut-edit-conflict");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_keybindings()[0].key, "mod+k")
    });
    press_key(cx, "escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-settings-keybinding-editor");
    workspace.read_with(cx, |ws, _| assert!(ws.settings_visible()));
    workspace.update_in(cx, |ws, w, cx| {
        ws.keybinding_filter
            .update(cx, |f, cx| f.set_value("command.palette", w, cx));
    });
    cx.run_until_parked();
    click_debug_selector(cx, "shortcut-key-0");
    cx.run_until_parked();
    press_key(cx, "alt-8");
    cx.run_until_parked();
    click_debug_selector(cx, "keybinding-edit-save");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_keybindings()[0].key, "alt+8")
    });
    click_debug_selector(cx, "shortcut-options-command.palette");
    cx.run_until_parked();
    click_debug_selector(cx, "shortcut-options-command.palette-option-reset-0");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_keybindings()[0].key, "mod+k")
    });
}

#[gpui::test]
fn settings_new_keybinding_previews_conflicts_and_applies_only_on_save(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(gpui::px(1040.), gpui::px(820.)));
    let checkout = bruhs_os::temp::tempdir().unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec![
            "-c",
            "user.name=Shortcut test",
            "-c",
            "user.email=shortcuts@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Initial",
        ],
    ] {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(checkout.path())
            .status()
            .unwrap()
            .success());
    }
    let saved = workspace.update_in(cx, |ws, w, cx| {
        let thread = ws.threads.iter_mut().find(|t| t.id == code).unwrap();
        thread.project_path = checkout.path().to_string_lossy().into_owned();
        thread.chat.update(cx, |chat, cx| {
            chat.set_project_context(thread.project_path.clone(), "Alpha", true, cx)
        });
        ws.active_thread_id = Some(code);
        ws.open_settings(&super::super::OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Keyboard, cx);
        ws.keybindings.clone()
    });
    let click = |cx: &mut gpui::VisualTestContext, id| {
        cx.run_until_parked();
        click_debug_selector(cx, id);
        cx.run_until_parked();
    };
    let shortcut = if cfg!(target_os = "macos") {
        "cmd-alt-v"
    } else {
        "ctrl-alt-v"
    };
    for cancel in [true, false] {
        click(cx, "desktop-keybindings-add");
        click(cx, "keybinding-new-command");
        let list = rendered_bounds(cx, "keybinding-new-command-list");
        let option = rendered_bounds(cx, "keybinding-new-command-option-branch.menu");
        if !list.contains(&option.center()) {
            cx.simulate_event(gpui::ScrollEvent {
                position: list.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(
                    px(0.),
                    list.center().y - option.center().y,
                )),
                ..Default::default()
            });
            cx.run_until_parked();
        }
        click(cx, "keybinding-new-command-option-branch.menu");
        workspace.read_with(cx, |ws, _| {
            assert_eq!(
                ws.keybinding_draft.as_ref().unwrap().command.as_deref(),
                Some("branch.menu")
            );
        });
        click(cx, "keybinding-new-record");
        press_key(
            cx,
            if cfg!(target_os = "macos") {
                "cmd-b"
            } else {
                "ctrl-b"
            },
        );
        assert_rendered_bounds(cx, "keybinding-new-conflict");
        // Keeping focus on the recorder must not replace the captured chord.
        press_key(cx, "z");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "keybinding-new-conflict");
        click(cx, "keybinding-new-record");
        press_key(cx, "escape");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "keybinding-new-conflict");
        workspace.read_with(cx, |ws, _| assert!(ws.keybinding_draft.is_some()));
        click(cx, "keybinding-new-record");
        press_key(cx, shortcut);
        click(cx, "keybinding-new-when");
        click(cx, "when-root-+ Group");
        press_key(cx, "escape");
        workspace.read_with(cx, |ws, _| {
            assert!(ws.settings_visible() && ws.keybinding_draft.is_some());
            assert!(ws.keybinding_when_open.is_none());
        });
        workspace.read_with(cx, |ws, _| assert_eq!(ws.keybindings, saved));
        if cancel {
            click(cx, "keybinding-new-cancel");
            workspace.read_with(cx, |ws, _| assert_eq!(ws.keybindings, saved));
        } else {
            click(cx, "keybinding-new-save");
            workspace.update_in(cx, |ws, w, cx| {
                let bindings = ws.snapshot(cx).keybindings;
                assert_eq!(bindings.len(), saved.len() + 1);
                let added = bindings.last().unwrap();
                assert_eq!(
                    (&*added.command, &*added.key, added.when.as_deref()),
                    (
                        "branch.menu",
                        "mod+alt+v",
                        Some("terminalFocus || !terminalFocus")
                    )
                );
                assert!(ws.keybinding_add_focus.is_focused(w));
                ws.close_transient_surfaces();
                cx.notify();
            });
            cx.run_until_parked();
            workspace.update_in(cx, |ws, w, cx| {
                ws.active_thread()
                    .unwrap()
                    .chat
                    .clone()
                    .update(cx, |chat, cx| chat.focus_composer(w, cx));
            });
            cx.run_until_parked();
            assert_rendered_bounds(cx, "desktop-composer-context-strip");
            assert_rendered_bounds(cx, "desktop-git-branch");
            assert_no_rendered_bounds(cx, "desktop-git-branch-menu");
            workspace.update_in(cx, |_, w, cx| {
                assert!(
                    w.available_actions(cx)
                        .iter()
                        .any(|a| a.name().ends_with("ToggleBranchMenu")),
                    "branch menu must be reachable from focus"
                );
                assert!(
                    w.bindings_for_action(&super::super::ToggleBranchMenu)
                        .iter()
                        .any(|b| b
                            .keystrokes()
                            .iter()
                            .any(|k| k.inner() == &gpui::Keystroke::parse(shortcut).unwrap())),
                    "saved shortcut must reach the action"
                );
            });
            press_key(cx, shortcut);
            assert_rendered_bounds(cx, "desktop-git-branch-menu");
        }
    }
}

#[gpui::test]
fn keybindings_sharing_a_chord_dispatch_the_command_for_the_current_focus(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::keybindings::Keybinding;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let key = if cfg!(target_os = "macos") {
        "cmd-alt-u"
    } else {
        "ctrl-alt-u"
    };
    workspace.update_in(cx, |ws, w, cx| {
        for (command, when) in [
            ("sidebar.toggle", "composerFocus"),
            ("settings.open", "!composerFocus"),
        ] {
            ws.keybindings.push(Keybinding {
                key: "mod+alt+u".into(),
                command: command.into(),
                when: Some(when.into()),
            });
        }
        ws.sync_keybindings(cx);
        ws.active_thread()
            .unwrap()
            .chat
            .clone()
            .update(cx, |c, cx| c.focus_composer(w, cx));
    });
    cx.run_until_parked();
    press_key(cx, key);
    workspace.update_in(cx, |ws, w, cx| {
        assert!(!ws.sidebar_visible);
        assert!(!ws.settings_visible());
        ws.workspace_focus_handle.focus(w, cx);
    });
    press_key(cx, key);
    workspace.read_with(cx, |ws, _| assert!(ws.settings_visible()));
}

#[gpui::test]
fn workspace_focus_shortcuts_cycle_visible_areas_and_restore_the_sidebar(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::workspace_focus::Area;

    cx.executor().allow_parking();
    let (workspace, cx, thread_id, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.details.close();
        ws.details.hidden_inline.insert(thread_id.clone());
        ws.close_panel(&super::super::ClosePanel, window, cx);
        ws.terminal_drawer_open = false;
        cx.notify();
    });
    cx.simulate_resize(gpui::size(
        bruhs_ui::zoom::window_px(1720.0),
        bruhs_ui::zoom::window_px(800.0),
    ));
    cx.run_until_parked();
    let (sidebar, content, composer, details, panel) = workspace.update_in(cx, |ws, window, cx| {
        let sidebar = ws.sidebar_search.focus_handle(cx);
        sidebar.focus(window, cx);
        assert!(ws
            .area_focus
            .handle(Area::Sidebar)
            .contains(&sidebar, window));
        (
            sidebar,
            ws.area_focus.handle(Area::Content).clone(),
            ws.active_thread()
                .unwrap()
                .chat
                .read(cx)
                .input_state
                .focus_handle(cx),
            ws.details.card.clone(),
            ws.area_focus.handle(Area::Panel).clone(),
        )
    });
    cx.run_until_parked();
    let assert_focus =
        |cx: &mut gpui::VisualTestContext, area: Area, handle: &gpui::FocusHandle| {
            cx.update(|window, cx| {
                assert!(
                    handle.contains_focused(window, cx),
                    "expected {area:?} ({handle:?}), got {:?}",
                    window.focused(cx),
                );
            });
        };
    press_key(cx, "f6");
    assert_focus(cx, Area::Content, &content);
    press_key(cx, "f6");
    assert_focus(cx, Area::Composer, &composer);
    press_key(cx, "f6");
    assert_focus(cx, Area::Sidebar, &sidebar);
    press_key(cx, "shift-f6");
    assert_focus(cx, Area::Composer, &composer);
    workspace.update_in(cx, |ws, _, cx| {
        ws.details.hidden_inline.remove(&thread_id);
        cx.notify();
    });
    cx.run_until_parked();
    press_key(cx, "f6");
    assert_focus(cx, Area::Details, &details);
    press_key(cx, "shift-f6");
    assert_focus(cx, Area::Composer, &composer);
    workspace.update_in(cx, |ws, _, cx| {
        ws.details.hidden_inline.insert(thread_id);
        ws.set_tasks_panel_visible(true, cx);
        let binding = ws
            .keybindings
            .iter_mut()
            .find(|rule| rule.command == "workspace.focusNext" && rule.when.is_none())
            .unwrap();
        binding.key = "alt+f7".into();
        ws.sync_keybindings(cx);
        cx.notify();
    });
    cx.run_until_parked();
    press_key(cx, "f6");
    assert_focus(cx, Area::Composer, &composer);
    press_key(cx, "alt-f7");
    assert_focus(cx, Area::Panel, &panel);
    press_key(cx, "alt-f7");
    assert_focus(cx, Area::Sidebar, &sidebar);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::super::OpenSettings, window, cx)
    });
    cx.run_until_parked();
    let (nav, settings) = workspace.read_with(cx, |ws, _| {
        (
            ws.area_focus.handle(Area::SettingsNav).clone(),
            ws.area_focus.handle(Area::SettingsContent).clone(),
        )
    });
    cx.update(|window, cx| nav.focus(window, cx));
    press_key(cx, "alt-f7");
    assert_focus(cx, Area::SettingsContent, &settings);
    press_key(cx, "shift-f6");
    assert_focus(cx, Area::SettingsNav, &nav);
}

#[gpui::test]
fn usage_metric_keybindings_can_be_remapped(cx: &mut gpui::TestAppContext) {
    // Opening Usage starts a report load on the desktop runtime.
    cx.executor().allow_parking();
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| ws.open_usage_dashboard(window, cx));
    cx.run_until_parked();
    assert_rendered_bounds(cx, "usage-mode-Limits");
    click_debug_selector(cx, "usage-sources");
    cx.run_until_parked();
    press_key(cx, "escape");
    assert_rendered_bounds(cx, "usage-mode-Limits");
    press_key(cx, "c");
    assert_rendered_bounds(cx, "usage-mode-Cost");
    let day = if cfg!(target_os = "macos") {
        "cmd-!"
    } else {
        "ctrl-shift-1"
    };
    press_key(cx, day);
    click_debug_selector(cx, "usage-sources");
    cx.run_until_parked();
    press_key(cx, "escape");
    assert_rendered_bounds(cx, "usage-mode-Cost");
    assert_rendered_bounds(cx, "usage-selected-period-0");
    workspace.update_in(cx, |ws, _, cx| {
        let binding = ws
            .keybindings
            .iter_mut()
            .find(|rule| rule.command == "usage.tokens")
            .expect("Tokens shortcut");
        binding.key = "u".into();
        ws.sync_keybindings(cx);
    });
    press_key(cx, "t");
    assert_rendered_bounds(cx, "usage-mode-Cost");
    press_key(cx, "u");
    assert_rendered_bounds(cx, "usage-mode-Tokens");
    assert_rendered_bounds(cx, "usage-sources");
    press_key(cx, "escape");
    assert_no_rendered_bounds(cx, "usage-mode-Tokens");
}
