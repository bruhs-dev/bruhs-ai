use super::*;

#[gpui::test]
fn meeting_recording_search_never_enables_recording(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("Minimum attendees", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(ws.settings_section, SettingsSection::Meetings);
        assert!(!ws.meetings_hub.read(cx).prefs.auto_record.enabled);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-auto-record");
    assert_no_rendered_bounds(cx, "desktop-settings-row-min-attendees");
    assert_no_rendered_bounds(cx, "desktop-settings-row-always-skip");
    workspace.update(cx, |ws, cx| {
        ws.update_meeting_prefs(
            |prefs| {
                prefs.auto_record.enabled = true;
                prefs.suppressed_events.push("private-event".into());
            },
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-min-attendees");
    assert_rendered_bounds(cx, "desktop-settings-row-prompt-before-starting");
    assert_rendered_bounds(cx, "desktop-settings-row-stop-delay");
    assert_rendered_bounds(cx, "desktop-settings-row-audio-driven");
    workspace.update(cx, |ws, cx| {
        ws.update_meeting_prefs(|prefs| prefs.auto_record.enabled = false, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-settings-row-audio-driven");
    assert_rendered_bounds(cx, "desktop-settings-skip-events");
}

#[gpui::test]
fn backup_restore_is_searchable(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("restore backup", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Backup
        );
    });
}

#[gpui::test]
fn maintenance_restart_scope_resets_to_the_environment_and_is_searchable(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("agent runs", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Maintenance,
            "search missed the description of the restart setting"
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-continue-threads");
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-continue-threads");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.settings_visible());
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.reveal_settings_row("desktop-settings-row-continue-threads".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-continue-threads");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(
            ws.snapshot(cx).project_defaults["/tmp/alpha"].continue_threads,
            Some(false)
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-continue-threads");
    workspace.update_in(cx, |ws, _, cx| {
        assert!(ws
            .snapshot(cx)
            .project_defaults
            .get("/tmp/alpha")
            .is_none_or(|p| p.continue_threads.is_none()));
    });
}

#[gpui::test]
fn setting_sources_open_project_and_reset_only_this_preference(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    const ROW: &str = "desktop-settings-row-continue-threads";
    const SOURCE: &str = "settings-continue-threads-source";
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Maintenance, cx);
        ws.project_defaults
            .entry("/tmp/alpha".into())
            .or_default()
            .continue_threads = Some(true);
        let beta = ws.project_defaults.entry("/tmp/beta".into()).or_default();
        beta.continue_threads = Some(false);
        beta.snooze_limited = Some(true);
        ws.reveal_settings_row(ROW.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "setting-source-project-/tmp/alpha");
    workspace.update_in(cx, |ws, w, _| {
        assert!(ws.first_override_project.is_focused(w))
    });
    cx.simulate_keystrokes("enter");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.settings_project_scope, "/tmp/alpha");
        assert_eq!(ws.settings_open_dropdown(), None);
        assert_eq!(
            ws.snapshot(cx).project_defaults["/tmp/alpha"].continue_threads,
            Some(true)
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert_eq!(ws.settings_open_dropdown(), Some(ROW));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert_eq!(ws.settings_open_dropdown(), Some(ROW));
    });
    cx.simulate_keystrokes("escape");
    workspace.update_in(cx, |ws, w, cx| {
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
        ws.select_settings_option("settings-project-defaults-scope", "", w, cx);
        ws.reveal_settings_row(ROW.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    click_debug_selector(cx, "setting-source-clear");
    workspace.update_in(cx, |ws, _, cx| {
        let saved = ws.snapshot(cx);
        assert!(!saved.project_defaults.contains_key("/tmp/alpha"));
        assert_eq!(saved.project_defaults["/tmp/beta"].continue_threads, None);
        assert_eq!(
            saved.project_defaults["/tmp/beta"].snooze_limited,
            Some(true)
        );
        assert!(ws.continue_threads("/tmp/beta"));
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
    });
}

#[gpui::test]
fn worktree_submodules_source_opens_advanced_project_and_resets_to_repo(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::WorktreeSubmodules as Submodules;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let repo = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"worktreeSubmodules":"top-level"}"#,
    )
    .unwrap();
    let path = super::super::super::role_settings_ui::project_value(repo.path().to_str().unwrap());
    let row = "desktop-settings-row-worktree-submodules";
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Worktrees, cx);
        ws.select_settings_option("settings-worktree-submodules", "inherit", w, cx);
        let project = ws.project_defaults.entry(path.to_owned()).or_default();
        project.submodules = Some(Submodules::None);
        project.start_from_remote = Some(true);
        ws.expand_settings_row(row);
        ws.reveal_settings_row(row.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-submodules-source");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_project_scope, path);
        assert!(ws.settings_advanced.contains("worktree-creation-advanced"));
        assert_eq!(ws.checkout_defaults.submodules, Some(Submodules::TopLevel));
    });
    click_debug_selector(cx, "settings-worktree-submodules-reset");
    workspace.update_in(cx, |ws, _, cx| {
        let saved = ws.snapshot(cx);
        assert_eq!(saved.project_defaults[path].submodules, None);
        assert_eq!(saved.project_defaults[path].start_from_remote, Some(true));
        assert_eq!(
            saved.worktree_prefs.unwrap().submodules,
            Submodules::FromProject
        );
    });
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"worktreeSubmodules":"recursive"}"#,
    )
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.checkout_defaults.submodules, Some(Submodules::Recursive))
    });
}

#[gpui::test]
fn worktree_custom_after_off_keeps_cleanup_disabled_and_reset_restores_environment(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Worktrees, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", w, cx);
        ws.cleanup_deleted_worktrees = true;
        ws.worktree_retention.inactive_days = Some(4);
        ws.select_settings_option("settings-worktree-cleanup-mode", "off", w, cx);
        ws.select_settings_option("settings-worktree-cleanup-mode", "custom", w, cx);
        let p = &ws.project_defaults["/tmp/alpha"];
        assert_eq!(p.cleanup_deleted_worktrees, Some(false));
        assert_eq!(p.worktree_retention.unwrap().inactive_days, None);
        ws.reveal_settings_row("settings-row-worktree-cleanup-mode".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-cleanup-mode-reset");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.cleanup_rules("/tmp/alpha").0);
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
        assert_eq!(ws.worktree_retention.inactive_days, Some(4));
    });
}

#[gpui::test]
fn branch_prefix_source_resets_only_prefixes_across_projects(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Worktrees, cx);
        for (name, prefix) in [("/tmp/alpha", ""), ("/tmp/beta", "bruhs")] {
            let p = ws.project_defaults.entry(name.into()).or_default();
            p.branch_prefix = Some(prefix.into());
            p.branch_instructions = Some("Keep the issue ID.".into());
        }
        ws.reveal_settings_row("worktree-naming-prefix".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "worktree-naming-prefix-source");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "setting-source-project-/tmp/alpha");
    assert_rendered_bounds(cx, "setting-source-project-/tmp/beta");
    click_debug_selector(cx, "setting-source-clear");
    workspace.update_in(cx, |ws, _, cx| {
        for path in ["/tmp/alpha", "/tmp/beta"] {
            let saved = ws.snapshot(cx);
            assert_eq!(saved.project_defaults[path].branch_prefix, None);
            assert_eq!(
                saved.project_defaults[path].branch_instructions.as_deref(),
                Some("Keep the issue ID.")
            );
            assert_eq!(
                ws.effective_branch_naming(path).prefix,
                ws.branch_naming.prefix
            );
        }
    });
}

#[gpui::test]
fn worktree_submodule_defaults_preserve_existing_workspace_files(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    use bruhs_models::logic::run_place::WorktreeSubmodules;

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let legacy = dir.path().join("existing.json");
    let mut upgrade = cx.clone();
    let (new, cx) = launch(cx, &dir.path().join("new.json"));
    let mut state = new.update_in(cx, |ws, _, cx| {
        assert_eq!(
            ws.worktree_prefs.submodules,
            WorktreeSubmodules::FromProject
        );
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    state.as_object_mut().unwrap().remove("worktree_prefs");
    std::fs::write(&legacy, serde_json::to_vec(&state).unwrap()).unwrap();
    let (upgraded, cx) = launch(&mut upgrade, &legacy);
    upgraded.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_prefs.submodules, WorktreeSubmodules::None);
    });
}

#[gpui::test]
fn new_thread_workspace_uses_scoped_defaults_and_preserves_draft_selection(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::WorkspaceChoice::{Checkout, NewWorktree};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let repo = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"defaultThreadEnvMode":"worktree"}"#,
    )
    .unwrap();
    let path = super::super::super::role_settings_ui::project_value(repo.path().to_str().unwrap());
    let id = "settings-new-thread-placement";
    let scope = "settings-project-defaults-scope";
    let (draft, sibling) = workspace.update_in(cx, |ws, w, cx| {
        ws.new_thread_in_project("Example".into(), path.into(), w, cx);
        let first = ws.active_thread().unwrap().chat.clone();
        ws.new_thread_in_project("Example".into(), path.into(), w, cx);
        (first, ws.active_thread().unwrap().chat.clone())
    });
    cx.run_until_parked();
    assert_eq!(
        sibling.read_with(cx, |chat, _| chat.run_choice),
        NewWorktree
    );
    draft.update(cx, |chat, cx| chat.choose_run_choice(Checkout, cx));
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        assert_eq!(ws.run_choice, None);
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Projects, cx);
        ws.select_settings_option(scope, "", w, cx);
        ws.select_settings_option(id, "checkout", w, cx);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        ws.select_settings_option(scope, path, w, cx);
        ws.select_settings_option(id, "new_worktree", w, cx);
        assert_eq!(sibling.read(cx).run_choice, NewWorktree);
        assert_eq!(draft.read(cx).run_choice, Checkout);
        let snapshot = ws.snapshot(cx);
        assert_eq!(snapshot.run_choice, "checkout");
        let saved = snapshot
            .threads
            .into_iter()
            .find(|t| draft.read(cx).thread_id.as_ref() == Some(&t.id))
            .unwrap();
        let loaded = Workspace::create_thread_from_persisted(
            saved,
            &ws.current_model,
            ws.permission_mode,
            w,
            cx,
        );
        ws.stamp_chat_run_prefs(&loaded.chat, cx);
        assert_eq!(loaded.chat.read(cx).run_choice, Checkout);
        assert_eq!(
            loaded
                .chat
                .read(cx)
                .draft_placement
                .as_ref()
                .unwrap()
                .choice,
            Checkout
        );
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.select_settings_option(id, "inherit", w, cx);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        assert!(ws
            .project_defaults
            .get(path)
            .and_then(|p| p.placement)
            .is_none());
        ws.select_settings_option(scope, "", w, cx);
        ws.select_settings_option(id, "inherit", w, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        sibling.read_with(cx, |chat, _| chat.run_choice),
        NewWorktree
    );
    assert_eq!(draft.read_with(cx, |chat, _| chat.run_choice), Checkout);
    // Once placed, the same chip explicitly edits the default for future threads.
    draft.update(cx, |chat, cx| {
        chat.lock_place(None, None, cx);
        chat.choose_run_choice(Checkout, cx);
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.project_defaults[path].placement, Some(Checkout));
        assert_eq!(ws.run_choice, None);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        assert_eq!(draft.read(cx).project_path, path);
        assert!(draft.read(cx).run_locked);
    });
}

#[gpui::test]
fn an_existing_environment_placement_survives_the_upgrade(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    use bruhs_models::logic::run_place::WorkspaceChoice;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut upgrade = cx.clone();
    let (fresh, cx) = launch(cx, &dir.path().join("fresh.json"));
    let mut state = fresh.update_in(cx, |ws, _, cx| {
        assert!(ws.run_choice.is_none());
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    state["run_choice"] = "new_worktree".into();
    let path = dir.path().join("old.json");
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let (legacy, cx) = launch(&mut upgrade, &path);
    legacy.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.run_choice, Some(WorkspaceChoice::NewWorktree));
        assert_eq!(ws.snapshot(cx).run_choice, "new_worktree");
    });
}

#[gpui::test]
fn default_model_automatic_prefers_a_ready_runtime_and_restores_an_explicit_model(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::launch::{init, launch};
    use bruhs_core::agent::health::{ProviderHealth, Status};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut restart = cx.clone();
    let (fresh, cx) = launch(cx, &path);
    let mut legacy = fresh.update_in(cx, |ws, window, cx| {
        assert!(ws.snapshot(cx).current_model.is_none());
        ws.thread_catalog = WriterCatalog::saved_model_metadata().into();
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedOut),
            ProviderHealth::new(AgentProvider::Codex, Status::SignedIn),
        ]);
        ws.new_thread_in_project("Alpha".into(), "/tmp/alpha".into(), window, cx);
        assert_eq!(
            AgentProvider::for_model(&ws.active_thread().unwrap().chat.read(cx).model_id),
            AgentProvider::Codex
        );
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    legacy["current_model"] = "claude-sonnet-4-6".into();
    let path = dir.path().join("legacy.json");
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let (restored, cx) = launch(&mut restart, &path);
    restored.update_in(cx, |ws, w, cx| {
        assert!(ws.explicit_model);
        ws.health_result = Some(vec![ProviderHealth::new(
            AgentProvider::Codex,
            Status::SignedIn,
        )]);
        ws.new_general_thread(w, cx);
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).model_id,
            "claude-sonnet-4-6"
        );
    });
}

#[gpui::test]
fn new_threads_use_the_last_model_to_start_a_turn(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let chat = workspace.read_with(cx, |ws, _| ws.active_thread().unwrap().chat.clone());
    let original = workspace.read_with(cx, |ws, _| ws.current_model.clone());
    workspace.update(cx, |ws, cx| ws.set_current_model("gpt-5.5", cx));
    workspace.read_with(cx, |ws, _| assert_eq!(ws.current_model, original));
    chat.update(cx, |_, cx| {
        cx.emit(crate::views::chat::ChatViewEvent::TurnStarted {
            model_id: "gpt-5.5".into(),
            branch: None,
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.snapshot(cx).current_model.as_deref(), Some("gpt-5.5"));
        ws.project_defaults
            .entry("/tmp/project".into())
            .or_default()
            .model = Some("sonnet".into());
        ws.new_thread_in_project("Project".into(), "/tmp/project".into(), window, cx);
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).model_id,
            "gpt-5.5"
        );
    });
}

#[gpui::test]
fn settings_empty_project_list_opens_add_project_without_reassigning_the_thread(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::{PalettePickerPage, SettingsSection, TopLayer};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
        assert!(ws.settings_project_options(cx).is_empty());
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-add-project");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");
    workspace.read_with(cx, |ws, _| {
        assert!(matches!(
            ws.top_layer,
            Some(TopLayer::ProjectPicker {
                palette_page: Some(PalettePickerPage::AddProject),
                thread: None,
                ..
            })
        ));
    });
}

#[gpui::test]
fn settings_task_and_source_scope_only_appear_with_a_choice(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(Default::default(), cx);
        });
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    let scope = "settings-project-defaults-scope";
    assert_no_rendered_bounds(cx, scope);
    assert_rendered_bounds(cx, "reactive-New task");
    workspace.update(cx, |ws, cx| {
        ws.set_settings_section(SettingsSection::SourceControl, cx)
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, scope);
    assert_rendered_bounds(cx, "desktop-settings-row-auto-pull");
    workspace.update(cx, |ws, cx| {
        ws.project_defaults.entry("/tmp/alpha".into()).or_default();
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, scope);
    workspace.update(cx, |ws, cx| {
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx)
    });
    cx.run_until_parked();
    click_debug_selector(cx, scope);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-project-defaults-scope-option-/tmp/alpha");
}

#[gpui::test]
fn new_project_settings_search_opens_projects(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("repository owner directory", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, SettingsSection::Projects);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-project-start-folder");
    assert_rendered_bounds(cx, "desktop-settings-row-clone-host-folders");
}

#[gpui::test]
fn agent_notification_save_tracks_quiet_hours_and_reverted_switches(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{QuietHours, ReactiveCommand, ReactiveSnapshot};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(1000.)));
    let mut snapshot = ReactiveSnapshot::default();
    snapshot.notification_settings.quiet_hours = Some(QuietHours {
        start: "22:00".into(),
        end: "07:00".into(),
        time_zone: "UTC".into(),
    });
    let panel = workspace.update_in(cx, |ws, w, cx| {
        ws.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(snapshot.clone(), cx)
        });
        ws.open_settings(&OpenSettings, w, cx);
        ws.reactive_automations.clone()
    });
    cx.run_until_parked();
    let save = "reactive-save-notifications";
    click_debug_selector(cx, "reactive-Updates");
    click_debug_selector(cx, "reactive-Updates");
    click_debug_selector(cx, save);
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click_debug_selector(cx, "settings-agent-notifications-Start-control");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("21:30");
    cx.run_until_parked();
    snapshot.notification_settings.system_ask = true;
    panel.update(cx, |panel, cx| panel.show_snapshot_for_test(snapshot, cx));
    cx.run_until_parked();
    click_debug_selector(cx, save);
    panel.read_with(cx, |panel, _| {
        let [ReactiveCommand::SetNotificationSettings { settings }] = panel.sent_for_test() else {
            panic!("Expected one notification change");
        };
        assert_eq!(settings.quiet_hours.as_ref().unwrap().start, "21:30");
    });
}

#[gpui::test]
fn notifications_open_from_settings_search(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("Quiet hours", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Notifications
        );
        assert_eq!(ws.ui_language(), crate::views::language::Language::system());
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-thread-notifications");
}
