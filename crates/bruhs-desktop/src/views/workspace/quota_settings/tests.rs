use super::super::EpochMs;
#[gpui::test]
fn quota_policy_scopes_snooze_and_rejects_stale_turns(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, id, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |this, _, cx| {
        this.choose_quota_preference("settings-quota-snooze", "on", cx);
        let t = this.threads.iter().find(|t| t.id == id).unwrap();
        let model = t.chat.read(cx).model_id.clone();
        let current = t.chat.read(cx).turn_generation();
        let at = EpochMs::now().as_millis() + 120_000;
        this.schedule_limited_thread(&id, &model, current.wrapping_add(1), at, cx);
        assert_eq!(
            this.threads
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .snoozed_until_ms,
            None
        );
        assert!(this
            .schedule_limited_thread(&id, &model, current, at, cx)
            .is_none());
        assert_eq!(
            this.snapshot(cx)
                .threads
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
                .snoozed_until_ms,
            Some(at)
        );
        this.settings_project_scope = "/tmp/project-scope".into();
        this.choose_quota_preference("settings-quota-resume", "on", cx);
        assert!(this.quota_preferences("/tmp/project-scope").resume);
        assert!(!this.quota_preferences("/tmp/other").resume);
        this.choose_quota_preference("settings-quota-resume", "inherit", cx);
        assert!(!this.quota_preferences("/tmp/project-scope").resume);
    });
}
