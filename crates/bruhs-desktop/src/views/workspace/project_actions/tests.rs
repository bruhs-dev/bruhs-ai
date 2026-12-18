use super::{OpenSettings, SettingsSection};
#[gpui::test]
fn idle_actions_follow_sidebar_transitions_once_per_activity(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general, code) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, _, cx| {
        let action = serde_json::from_value(
            serde_json::json!({"id":"tidy","name":"Tidy","command":"pwd","run_on_settle":true}),
        )
        .unwrap();
        workspace
            .project_actions
            .insert("/tmp/alpha".into(), vec![action]);
        workspace.idle_settle_days = 1;
        workspace.threads[1].updated_at_ms = bruhs_models::EpochMs::UNIX_EPOCH;
        // Arrival in a running workspace never triggers an old command.
        assert!(workspace.new_idle_action_threads(cx).is_empty());
        workspace.threads[1].updated_at_ms = bruhs_models::EpochMs::now();
        assert!(workspace.new_idle_action_threads(cx).is_empty());
        workspace.threads[1].updated_at_ms = bruhs_models::EpochMs::new(1234).unwrap();
        workspace.unread_thread_ids.insert(code.clone());
        assert!(workspace.new_idle_action_threads(cx).is_empty());
        workspace.unread_thread_ids.remove(&code);
        assert_eq!(workspace.new_idle_action_threads(cx), vec![code.clone()]);
        workspace.active_thread_id = Some(code);
        assert!(workspace.new_idle_action_threads(cx).is_empty());
        workspace.active_thread_id = Some(general);
        assert!(workspace.new_idle_action_threads(cx).is_empty());
    });
}

#[gpui::test]
fn project_actions_save_and_edit_in_the_selected_checkout(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    let project = bruhs_os::temp::tempdir().unwrap();
    let path = project.path().to_string_lossy().to_string();
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(SettingsSection::Projects, cx);
        workspace.settings_project_scope = path.clone();
        workspace.edit_project_action(None, window, cx);
        workspace
            .action_editor
            .name
            .update(cx, |f, cx| f.set_value("Verify checkout", window, cx));
        workspace
            .action_editor
            .command
            .update(cx, |f, cx| f.set_value("pwd > checkout.txt", window, cx));
        workspace
            .action_editor
            .shortcut
            .update(cx, |field, cx| field.set_value("mod+,", window, cx));
        workspace.save_project_action(cx);
        assert!(workspace
            .action_editor
            .error
            .as_deref()
            .unwrap()
            .contains("already assigned"));
        workspace
            .action_editor
            .shortcut
            .update(cx, |field, cx| field.set_value("ctrl+shift+k", window, cx));
        workspace
            .action_editor
            .preview_url
            .update(cx, |field, cx| field.set_value("file:///tmp", window, cx));
        workspace.save_project_action(cx);
        assert!(workspace
            .action_editor
            .error
            .as_deref()
            .unwrap()
            .contains("preview URL"));
        workspace.action_editor.preview_url.update(cx, |field, cx| {
            field.set_value("http://localhost:4173/preview", window, cx)
        });
        workspace.action_editor.auto_open_preview = true;
        workspace.save_project_action(cx);
        let saved = workspace.snapshot(cx);
        assert_eq!(saved.project_actions[&path].len(), 1);
        let action = saved.project_actions[&path][0].clone();
        assert_eq!(action.shortcut.as_deref(), Some("ctrl+shift+k"));
        assert_eq!(
            action.preview_url.as_deref(),
            Some("http://localhost:4173/preview")
        );
        assert!(action.auto_open_preview);
        assert_eq!(
            workspace.action_checkout(cx).as_deref(),
            Some(path.as_str())
        );
        workspace.edit_project_action(Some(action), window, cx);
        workspace
            .action_editor
            .command
            .update(cx, |f, cx| f.set_value("pwd", window, cx));
        workspace.save_project_action(cx);
        assert_eq!(
            workspace.snapshot(cx).project_actions[&path][0].command,
            "pwd"
        );
    });
}
