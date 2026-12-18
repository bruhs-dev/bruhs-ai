use super::*;

#[test]
#[cfg(unix)]
fn desktop_state_and_backup_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!(
        "bruhs-desktop-private-state-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("desktop-state.json");
    write_desktop_state_atomically(&path, &PersistedWorkspaceState::default(), 1).unwrap();
    write_desktop_state_atomically(&path, &PersistedWorkspaceState::default(), 2).unwrap();
    for file in [&path, &desktop_state_backup_path(&path)] {
        assert_eq!(
            fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn desktop_state_write_preserves_crash_leftovers() {
    let dir = std::env::temp_dir().join(format!(
        "bruhs-desktop-stale-temp-{}",
        bruhs_models::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("desktop-state.json");
    let orphan = dir.join(".desktop-state.json.1.tmp");
    fs::write(&orphan, "recoverable orphan").unwrap();
    write_desktop_state_atomically(&path, &PersistedWorkspaceState::default(), 1).unwrap();
    assert_eq!(fs::read_to_string(&orphan).unwrap(), "recoverable orphan");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn independent_native_writers_cannot_replace_a_newer_workspace() {
    use super::super::{save_desktop_state, AtomicOrdering, PersistenceCoordinator};
    let dir = std::env::temp_dir().join(format!(
        "bruhs-native-conflict-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("state.json");
    let first = std::sync::Arc::new(PersistenceCoordinator::default());
    let stale = std::sync::Arc::new(PersistenceCoordinator::default());
    first.latest_generation.store(1, AtomicOrdering::Release);
    stale.latest_generation.store(1, AtomicOrdering::Release);
    save_desktop_state(
        Some(path.clone()),
        PersistedWorkspaceState {
            current_model: Some("newer-state".into()),
            ..Default::default()
        },
        first,
        1,
    )
    .unwrap();
    let result = save_desktop_state(
        Some(path.clone()),
        PersistedWorkspaceState {
            current_model: Some("stale-state".into()),
            ..Default::default()
        },
        stale,
        1,
    );
    assert!(result.is_err(), "a separate stale writer must fail closed");
    assert_eq!(
        load_desktop_state_from_path(&path)
            .unwrap()
            .unwrap()
            .current_model
            .as_deref(),
        Some("newer-state")
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn desktop_state_writes_should_be_atomic_and_keep_one_backup() {
    let dir = std::env::temp_dir().join(format!(
        "bruhs-desktop-persistence-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("desktop-state.json");
    let first = PersistedWorkspaceState {
        current_model: Some("first-model".to_string()),
        ..PersistedWorkspaceState::default()
    };
    let second = PersistedWorkspaceState {
        current_model: Some("second-model".to_string()),
        ..PersistedWorkspaceState::default()
    };

    write_desktop_state_atomically(&path, &first, 1).expect("first state should write atomically");
    write_desktop_state_atomically(&path, &second, 2)
        .expect("second state should replace the first atomically");

    let current = load_desktop_state_from_path(&path)
        .expect("current state should parse")
        .expect("current state should exist");
    let backup = load_desktop_state_from_path(&desktop_state_backup_path(&path))
        .expect("backup state should parse")
        .expect("backup state should exist");
    assert_eq!(current.current_model.as_deref(), Some("second-model"));
    assert_eq!(backup.current_model.as_deref(), Some("first-model"));
    assert!(
        fs::read_dir(&dir)
            .expect("persistence directory should be readable")
            .all(|entry| !entry
                .expect("persistence entry should be readable")
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")),
        "successful atomic writes should not leave temporary files"
    );

    fs::remove_dir_all(dir).expect("persistence test directory should be removable");
}

#[test]
fn desktop_state_load_should_recover_from_valid_backup() {
    let dir = std::env::temp_dir().join(format!(
        "bruhs-desktop-recovery-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("desktop-state.json");
    let first = PersistedWorkspaceState {
        current_model: Some("recoverable-model".to_string()),
        ..PersistedWorkspaceState::default()
    };
    let second = PersistedWorkspaceState {
        current_model: Some("newer-model".to_string()),
        ..PersistedWorkspaceState::default()
    };
    write_desktop_state_atomically(&path, &first, 1).expect("first state should write atomically");
    write_desktop_state_atomically(&path, &second, 2).expect("second state should create a backup");
    fs::write(&path, "{ invalid json")
        .expect("current state should be corruptible for recovery test");

    let (recovered, warning, _) = load_desktop_state_with_backup(&path);
    assert_eq!(
        recovered
            .expect("backup should recover state")
            .current_model
            .as_deref(),
        Some("recoverable-model")
    );
    assert!(
        warning
            .as_deref()
            .is_some_and(|warning| warning.contains("Recovered the previous state")),
        "recovery should return a visible warning"
    );

    fs::remove_dir_all(dir).expect("recovery test directory should be removable");
}

#[test]
fn command_actions_should_match_web_reference() {
    assert_eq!(COMMAND_BAR_INPUT_PLACEHOLDER, "What do you need?");
    assert_eq!(COMMAND_BAR_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(COMMAND_BAR_LABEL_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(COMMAND_BAR_INPUT_TEXT_SIZE_PX, 13.0);
    assert_eq!(COMMAND_BAR_INPUT_X_PADDING_PX, 16.0);
    assert_eq!(COMMAND_BAR_INPUT_Y_PADDING_PX, 12.0);
    assert_eq!(COMMAND_BAR_OVERLAY_OPACITY, 0.70);
    assert_eq!(COMMAND_BAR_LIST_MAX_HEIGHT_PX, 576.0);
    assert_eq!(COMMAND_BAR_LIST_X_PADDING_PX, 8.0);
    assert_eq!(COMMAND_BAR_LIST_Y_PADDING_PX, 8.0);
    assert_eq!(COMMAND_BAR_EMPTY_X_PADDING_PX, 16.0);
    assert_eq!(COMMAND_BAR_EMPTY_Y_PADDING_PX, 32.0);
    assert_eq!(COMMAND_BAR_ACTION_RADIUS_PX, 8.0);
    assert_eq!(COMMAND_BAR_ACTION_TEXT_SIZE_PX, 12.0);
    assert_eq!(COMMAND_BAR_ACTION_X_PADDING_PX, 12.0);
    assert_eq!(COMMAND_BAR_ACTION_Y_PADDING_PX, 8.0);
    // The chosen row takes `theme::selection()` and hover `theme::fill_hover()`.
    assert_eq!(COMMAND_BAR_GROUP_TEXT_SIZE_PX, 12.0);
    assert_eq!(COMMAND_BAR_GROUP_X_PADDING_PX, 12.0);
    assert_eq!(COMMAND_BAR_GROUP_BOTTOM_PADDING_PX, 4.0);
    assert_eq!(COMMAND_BAR_GROUP_TOP_PADDING_PX, 12.0);
    assert_eq!(COMMAND_BAR_FOOTER_TEXT_SIZE_PX, 12.0);
    assert_eq!(COMMAND_BAR_FOOTER_X_PADDING_PX, 16.0);
    assert_eq!(COMMAND_BAR_FOOTER_Y_PADDING_PX, 8.0);
    // The footer's line is `theme::hairline()`.
    assert_eq!(COMMAND_BAR_FOOTER_HINT_GAP_PX, 4.0);
    let actions = COMMAND_ACTIONS
        .iter()
        .map(|action| (action.id, action.group, action.label, action.hint))
        .collect::<Vec<_>>();
    assert_eq!(
        actions,
        [
            ("nav-chat", "Navigate", "Threads", "conversations"),
            ("nav-inbox", "Navigate", "Inbox", "messages and replies"),
            (
                "nav-knowledge",
                "Navigate",
                "Knowledge",
                "documents & sources"
            ),
            ("nav-tasks", "Navigate", "Tasks", "projects & issues"),
            ("nav-calendar", "Navigate", "Calendar", "schedule & events"),
            ("nav-life", "Navigate", "Life", "finance, health & habits",),
            (
                "nav-automations",
                "Navigate",
                "Agent workflows",
                "permissions, jobs & audit",
            ),
            (
                "nav-meetings",
                "Navigate",
                "Meetings",
                "recorded conversations"
            ),
            (
                "nav-workbench",
                "Navigate",
                "Workbench",
                "agents, delivery, verification, usage and providers"
            ),
            (
                "open-usage",
                "Navigate",
                "Usage",
                "provider limits, tokens, and cost"
            ),
            (
                "nav-whiteboards",
                "Navigate",
                "Whiteboards",
                "local diagrams for this project"
            ),
            (
                "new-whiteboard",
                "Create",
                "New whiteboard",
                "draw and link a project diagram"
            ),
            ("nav-people", "Navigate", "People", "meeting profiles"),
            ("nav-search", "Navigate", "Search", "everything, instantly"),
            (
                "nav-terminal",
                "Navigate",
                "Terminal",
                "shells, no thread needed"
            ),
            (
                "open-project",
                "Agent",
                "Choose project folder",
                "attach a folder to this thread"
            ),
            ("new-thread", "Agent", "New thread", "⌘⇧O"),
            (
                "import-thread",
                "Agent",
                "Import thread...",
                "Claude Code, Codex, Cursor"
            ),
            (
                "move-in",
                "Agent",
                "Move in...",
                "OpenClaw, Hermes Agent, a prompt"
            ),
            ("pin-thread", "Actions", "Pin / unpin thread", "⌘⇧P"),
            (
                "settle-thread",
                "Actions",
                "Settle / unsettle thread",
                "⌘⇧S"
            ),
            ("copy-thread-link", "Actions", "Copy thread link", "⌘⇧C"),
            (
                "copy-prompt-link",
                "Actions",
                "Copy prompt link",
                "Share the composer draft"
            ),
            (
                "copy-resume-command",
                "Actions",
                "Copy resume command",
                "Claude Code / Codex"
            ),
            (
                "copy-thread-markdown",
                "Actions",
                "Copy thread as Markdown",
                "for Cursor and others"
            ),
            (
                "continue-in-workbench",
                "Actions",
                "Continue in workbench",
                "local task with this conversation"
            ),
            (
                "copy-pull-link",
                "Actions",
                "Copy pull request link",
                "open pull request"
            ),
            (
                "copy-pull-number",
                "Actions",
                "Copy pull request number",
                "# and the number"
            ),
            ("new-task", "Tasks", "New task", "create"),
            ("plan-day", "Planning", "Plan my day", "review focus blocks"),
            (
                "smart-scheduling",
                "Planning",
                "Smart scheduling",
                "availability, links & conflicts",
            ),
            ("new-document", "Knowledge", "New document", "Markdown note"),
            (
                "import-conversation",
                "Inbox",
                "Import conversation",
                "email, Slack, Discord, iMessage, X"
            ),
            (
                "new-web-clip",
                "Knowledge",
                "Save web clip",
                "source & excerpt"
            ),
            ("capture", "Actions", "Capture anything", "⌘⇧Space"),
            (
                "new-meeting-note",
                "Meetings",
                "New meeting note",
                "local text"
            ),
            ("toggle-sidebar", "View", "Toggle sidebar", "⌘B"),
            ("toggle-diff", "View", "Toggle diff panel", "⌘D"),
            ("toggle-panel", "View", "Toggle right panel", "⌘⌥B"),
            ("toggle-tasks", "View", "Toggle tasks panel", "⌘⇧T"),
            ("toggle-terminal", "View", "Toggle terminal", "⌘J"),
            ("new-terminal", "View", "New terminal", "project or home"),
            ("open-terminal", "View", "Open in system Terminal", "app"),
            ("local-servers", "View", "Open a local server…", "servers"),
            ("toggle-preview", "View", "Toggle preview", "⌘⇧J"),
            ("toggle-files", "View", "Toggle files panel", "project tree"),
            ("stash-prompt", "Actions", "Stash prompt", "⌘S"),
            ("open-in-editor", "Actions", "Open project in editor", "⌘⌥O"),
            ("model-picker", "Actions", "Model", "switch provider"),
            (
                "copy-prompt-link-with-context",
                "Actions",
                "Copy prompt link for this repository and model",
                ""
            ),
            ("settings", "Actions", "Settings", "preferences"),
            ("report-bug", "Actions", "Report a bug", "opens browser"),
            (
                "workspace.focusNext",
                "Actions",
                "Focus next workspace area",
                "F6",
            ),
            (
                "workspace.focusPrevious",
                "Actions",
                "Focus previous workspace area",
                "Shift+F6",
            ),
        ]
    );
}

#[test]
fn command_action_filter_should_match_web_raw_query_behavior() {
    let matching_labels = COMMAND_ACTIONS
        .iter()
        .filter(|action| Workspace::command_action_matches_query(action, " "))
        .map(|action| action.label)
        .collect::<Vec<_>>();

    assert_eq!(
        matching_labels,
        [
            "Inbox",
            "Knowledge",
            "Tasks",
            "Calendar",
            "Life",
            "Agent workflows",
            "Meetings",
            "Workbench",
            "Usage",
            "Whiteboards",
            "New whiteboard",
            "People",
            "Search",
            "Terminal",
            "Choose project folder",
            "New thread",
            "Import thread...",
            "Move in...",
            "Pin / unpin thread",
            "Settle / unsettle thread",
            "Copy thread link",
            "Copy prompt link",
            "Copy resume command",
            "Copy thread as Markdown",
            "Continue in workbench",
            "Copy pull request link",
            "Copy pull request number",
            "New task",
            "Plan my day",
            "Smart scheduling",
            "New document",
            "Import conversation",
            "Save web clip",
            "Capture anything",
            "New meeting note",
            "Toggle sidebar",
            "Toggle diff panel",
            "Toggle right panel",
            "Toggle tasks panel",
            "Toggle terminal",
            "New terminal",
            "Open in system Terminal",
            "Open a local server…",
            "Toggle preview",
            "Toggle files panel",
            "Stash prompt",
            "Open project in editor",
            "Model",
            "Copy prompt link for this repository and model",
            "Report a bug",
            "Focus next workspace area",
            "Focus previous workspace area",
        ]
    );
}

#[test]
fn command_bar_selection_should_match_web_arrow_behavior() {
    assert_eq!(
        Workspace::move_command_selected_index(0, COMMAND_ACTIONS.len(), "ArrowDown"),
        Some(1)
    );
    assert_eq!(
        Workspace::move_command_selected_index(0, COMMAND_ACTIONS.len(), "down"),
        Some(1)
    );
    assert_eq!(
        Workspace::move_command_selected_index(
            COMMAND_ACTIONS.len() - 1,
            COMMAND_ACTIONS.len(),
            "ArrowDown"
        ),
        Some(0)
    );
    assert_eq!(
        Workspace::move_command_selected_index(0, COMMAND_ACTIONS.len(), "ArrowUp"),
        Some(COMMAND_ACTIONS.len() - 1)
    );
    assert_eq!(
        Workspace::move_command_selected_index(0, COMMAND_ACTIONS.len(), "up"),
        Some(COMMAND_ACTIONS.len() - 1)
    );
    assert_eq!(
        // Out-of-range indices clamp to the last row before moving.
        Workspace::move_command_selected_index(
            COMMAND_ACTIONS.len() + 1,
            COMMAND_ACTIONS.len(),
            "ArrowUp"
        ),
        Some(COMMAND_ACTIONS.len() - 2)
    );
    assert_eq!(
        Workspace::move_command_selected_index(0, 0, "ArrowDown"),
        Some(0)
    );
    assert_eq!(
        Workspace::move_command_selected_index(0, COMMAND_ACTIONS.len(), "Enter"),
        None
    );
    assert_eq!(Workspace::clamp_command_selected_index(12, 7), 6);
}

#[test]
fn desktop_model_settings_options_should_match_web_reference() {
    let models = MODEL_CATALOG
        .iter()
        .map(|model| (model.id, model.label, model.provider.as_str()))
        .collect::<Vec<_>>();

    assert_eq!(
        models,
        vec![
            ("cursor/default", "Cursor default", "cursor"),
            ("antigravity/default", "Antigravity default", "antigravity"),
            ("grok/default", "Grok default", "grok"),
            ("opencode/default", "OpenCode default", "opencode"),
        ]
    );

    let grouped = desktop_model_provider_groups_like_web()
        .into_iter()
        .map(|(provider, models)| {
            (
                provider.as_str(),
                models
                    .into_iter()
                    .map(|(_, model)| model.id)
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(
        grouped,
        vec![
            ("antigravity", vec!["antigravity/default"]),
            ("cursor", vec!["cursor/default"]),
            ("grok", vec!["grok/default"]),
            ("opencode", vec!["opencode/default"]),
        ]
    );

    assert_eq!(provider_label(AgentProvider::Claude), "Anthropic");
    assert_eq!(provider_label(AgentProvider::Codex), "OpenAI Codex");
    assert_eq!(assets::PROVIDER_LOGO_SIZE_PX, 12.0);
    assert_eq!(assets::PROVIDER_LOGO_OPACITY, 0.6);
}

#[test]
fn tasks_panel_shortcut_should_toggle_state_like_web_reference() {
    assert!(tasks_panel_visibility_after_toggle(false));
    assert!(!tasks_panel_visibility_after_toggle(true));
}

#[test]
fn plain_key_shortcuts_should_not_capture_focused_inputs_like_web_reference() {
    assert_eq!(DESKTOP_TEXT_INPUT_GUARDED_SHORTCUTS, ["/", "c"]);
    assert!(focused_input_should_receive_plain_shortcut("/", true));
    assert!(focused_input_should_receive_plain_shortcut("c", true));
    assert!(!focused_input_should_receive_plain_shortcut("/", false));
}

#[test]
fn permission_mode_should_be_workspace_global_like_web_reference() {
    let persisted = PersistedWorkspaceState {
        permission_mode: Some(PermissionMode::Plan),
        active_thread_id: Some("thread-1".to_string()),
        threads: vec![persisted_thread(
            "thread-1",
            "gpt-5.4",
            PermissionMode::AcceptEdits,
        )],
        ..PersistedWorkspaceState::default()
    };

    assert_eq!(
        initial_permission_mode_from_persisted(Some(&persisted)),
        PermissionMode::Plan
    );
    assert_eq!(
        restored_thread_model_id("claude-sonnet-4-6", "gpt-5.4"),
        "gpt-5.4"
    );
    assert_eq!(
        restored_thread_model_id("claude-sonnet-4-6", ""),
        "claude-sonnet-4-6"
    );
    assert_eq!(
        restored_thread_permission_mode(PermissionMode::Plan, PermissionMode::AcceptEdits),
        PermissionMode::Plan
    );
    assert_eq!(
        permission_mode_after_cycle(PermissionMode::Plan),
        PermissionMode::BypassPermissions
    );
}

#[test]
fn permission_mode_restore_should_migrate_from_active_thread_state() {
    let persisted = PersistedWorkspaceState {
        active_thread_id: Some("thread-2".to_string()),
        threads: vec![
            persisted_thread("thread-1", "gpt-5.4", PermissionMode::AcceptEdits),
            persisted_thread(
                "thread-2",
                "claude-sonnet-4-6",
                PermissionMode::BypassPermissions,
            ),
        ],
        ..PersistedWorkspaceState::default()
    };

    assert_eq!(
        initial_permission_mode_from_persisted(Some(&persisted)),
        PermissionMode::BypassPermissions
    );
}

#[test]
fn active_view_restore_should_start_in_chat_like_web_reference() {
    assert_eq!(
        initial_active_view_after_start(Some(AppView::Tasks)),
        AppView::Chat
    );
    assert_eq!(
        initial_active_view_after_start(Some(AppView::Calendar)),
        AppView::Chat
    );
    assert_eq!(initial_active_view_after_start(None), AppView::Chat);
}

#[test]
fn sidebar_restore_should_start_visible_like_web_reference() {
    assert!(initial_sidebar_visible_after_start(Some(false)));
    assert!(initial_sidebar_visible_after_start(Some(true)));
    assert!(initial_sidebar_visible_after_start(None));
}

#[test]
fn active_thread_restore_should_select_first_thread_like_web_reference() {
    let thread_ids = vec![
        "thread-1".to_string(),
        "thread-2".to_string(),
        "thread-3".to_string(),
    ];

    assert_eq!(
        initial_active_thread_id_after_start(Some("thread-3".to_string()), &thread_ids),
        Some("thread-1".to_string())
    );
    assert_eq!(
        initial_active_thread_id_after_start(Some("missing".to_string()), &thread_ids),
        Some("thread-1".to_string())
    );
    assert_eq!(initial_active_thread_id_after_start(None, &[]), None);
}

#[test]
fn task_selection_restore_should_start_empty_like_web_reference() {
    assert_eq!(
        initial_selected_project_after_start(Some("project-1".to_string())),
        None
    );
    assert_eq!(
        initial_selected_work_item_after_start(Some("task-1".to_string())),
        None
    );
    assert_eq!(initial_selected_project_after_start(None), None);
    assert_eq!(initial_selected_work_item_after_start(None), None);
}

#[test]
fn calendar_view_restore_should_start_fresh_like_web_reference() {
    let today = Date::new(2026, 5, 5).expect("test date should be valid");

    assert_eq!(
        initial_calendar_mode_after_start(Some(DesktopCalendarMode::Day)),
        DesktopCalendarMode::Month
    );
    assert_eq!(
        initial_calendar_mode_after_start(None),
        DesktopCalendarMode::Month
    );
    assert_eq!(
        initial_calendar_anchor_after_start(Some("2026-01-01"), today),
        today
    );
    assert_eq!(
        initial_selected_calendar_event_after_start(Some("event-1".to_string())),
        None
    );
    assert_eq!(initial_selected_calendar_event_after_start(None), None);
}

#[test]
fn desktop_sidebar_copy_should_match_web_reference() {
    assert_eq!(
        CHAT_NO_ACTIVE_THREAD_LABEL,
        "Pick a conversation, or start a new one."
    );
    assert_eq!(CHAT_NO_ACTIVE_THREAD_TEXT_SIZE_PX, 13.0);
    assert_eq!(THREAD_TITLE_GENERAL, "New thread");
}

#[test]
fn active_thread_delete_should_clear_selection_like_web_reference() {
    assert_eq!(
        thread_selection_after_delete(Some("thread-1".to_string()), "thread-1"),
        None
    );
    assert_eq!(
        thread_selection_after_delete(Some("thread-2".to_string()), "thread-1"),
        Some("thread-2".to_string())
    );
    assert_eq!(thread_selection_after_delete(None, "thread-1"), None);
}

#[test]
fn desktop_workspace_sidebar_typography_should_match_web_reference() {
    assert_eq!(WORKSPACE_SIDE_PANEL_WIDTH_PX, 248.0);
    assert_eq!(WORKSPACE_SIDE_PANEL_MIN_WIDTH_PX, 208.0);
    assert_eq!(WORKSPACE_SIDEBAR_BORDER_OPACITY, 0.50);
    assert_eq!(WORKSPACE_SIDEBAR_TAB_RADIUS_PX, 4.0);
}

#[test]
fn project_picker_directory_error_should_match_web_dialog_copy() {
    assert_eq!(
        project_picker_directory_error_like_web("Cannot read directory"),
        "Could not list directory"
    );
    assert_eq!(
        project_picker_directory_error_like_web("Path must be within your home directory"),
        "Could not list directory"
    );
}

#[test]
fn project_picker_recents_should_match_web_dedupe_order_and_cap() {
    let mut recents = (0..5)
        .map(|index| DesktopProjectLocation {
            path: format!("/projects/{index}"),
            name: format!("Project {index}"),
        })
        .collect::<Vec<_>>();

    push_recent_project(
        &mut recents,
        DesktopProjectLocation {
            path: "/projects/2".to_string(),
            name: "Renamed".to_string(),
        },
    );
    assert_eq!(
        recents
            .iter()
            .map(|project| project.path.as_str())
            .collect::<Vec<_>>(),
        vec![
            "/projects/2",
            "/projects/0",
            "/projects/1",
            "/projects/3",
            "/projects/4"
        ]
    );
    assert_eq!(recents[0].name, "Renamed");

    push_recent_project(
        &mut recents,
        DesktopProjectLocation {
            path: "/projects/5".to_string(),
            name: "Project 5".to_string(),
        },
    );
    assert_eq!(
        recents
            .iter()
            .map(|project| project.path.as_str())
            .collect::<Vec<_>>(),
        vec![
            "/projects/5",
            "/projects/2",
            "/projects/0",
            "/projects/1",
            "/projects/3"
        ]
    );
}

#[test]
fn read_project_directory_should_treat_empty_path_like_web_reference() {
    if home_dir_path().is_none() {
        return;
    }

    let home_listing =
        read_project_directory(None).expect("home directory should be listable in tests");
    let empty_listing = read_project_directory(Some(""))
        .expect("empty path should fall back to the home directory");

    assert_eq!(empty_listing.current, home_listing.current);
    assert_eq!(empty_listing.name, home_listing.name);
    assert_eq!(empty_listing.parent, home_listing.parent);
}

#[test]
fn read_project_directory_should_match_web_file_error() {
    let Some(home) = home_dir_path().and_then(|path| fs::canonicalize(path).ok()) else {
        return;
    };
    let Ok(cwd) = std::env::current_dir().and_then(fs::canonicalize) else {
        return;
    };
    if !cwd.starts_with(&home) {
        return;
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = cwd.join("target").join(format!(
        "desktop-list-dir-file-test-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("test directory should be creatable");
    let file = dir.join("not-a-directory");
    fs::write(&file, "not a directory").expect("test file should be writable");

    let result = read_project_directory(file.to_str());

    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir(&dir);
    assert_eq!(result.err().as_deref(), Some("Cannot read directory"));
}

#[test]
fn read_project_directory_should_match_web_filter_sort_and_parent_rules() {
    let Some(home) = home_dir_path().and_then(|path| fs::canonicalize(path).ok()) else {
        return;
    };
    let Ok(cwd) = std::env::current_dir().and_then(fs::canonicalize) else {
        return;
    };
    if !cwd.starts_with(&home) {
        return;
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = cwd.join("target").join(format!(
        "desktop-list-dir-rules-test-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("zeta")).expect("test directory should be creatable");
    fs::create_dir_all(root.join("alpha")).expect("test directory should be creatable");
    fs::create_dir_all(root.join(".hidden")).expect("hidden test directory should be creatable");
    fs::write(root.join("file.txt"), "not a directory").expect("test file should be writable");

    let listing = read_project_directory(root.to_str()).expect("test directory should be listable");
    let expected_parent = root.parent().map(|path| path.to_string_lossy().to_string());

    let _ = fs::remove_dir_all(&root);
    assert_eq!(listing.current, root.to_string_lossy());
    assert_eq!(listing.parent, expected_parent);
    assert_eq!(
        listing
            .dirs
            .iter()
            .map(|directory| directory.name.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "zeta"]
    );
}

#[test]
fn canonical_project_location_should_reject_empty_path_like_web_reference() {
    let result = canonical_project_location("", "Fallback");
    assert_eq!(result.err().as_deref(), Some("Path is required"));
}
