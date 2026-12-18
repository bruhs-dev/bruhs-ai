#[gpui::test]
fn manual_cleanup_only_appears_for_an_enabled_environment_policy(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        ws.maintenance.prefs.retention_days = 0;
        ws.maintenance.captures.days = Some(0);
        assert!(ws.delete_now_row(cx).is_none());
        ws.maintenance.captures.days = Some(7);
        assert!(ws.delete_now_row(cx).is_some());
        ws.maintenance.captures.days = Some(0);
        ws.maintenance.prefs.retention_days = 14;
        assert!(ws.delete_now_row(cx).is_some());
        ws.settings_project_scope = "/tmp/alpha".into();
        assert!(ws.delete_now_row(cx).is_none());
    });
}

#[gpui::test]
fn power_intervals_follow_pause_conditions_and_search(cx: &mut gpui::TestAppContext) {
    use super::super::{OpenSettings, SettingsSection};
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.maintenance.prefs.activity = Default::default();
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(SettingsSection::Maintenance, cx);
        ws.expand_settings_row("background-idle");
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-row-background-pause").is_some());
    assert!(cx.debug_bounds("background-idle").is_none());
    workspace.update_in(cx, |ws, window, cx| {
        ws.settings_advanced.remove("background-advanced");
        ws.maintenance.prefs.activity.locked = true;
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("Idle power check interval", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert!(ws.settings_advanced.contains("background-advanced"));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-idle").is_some());
    assert!(cx.debug_bounds("background-active").is_some());
}

#[gpui::test]
fn interval_choices_keep_unlisted_saved_values_and_fetch_makes_the_profile_custom(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        ws.maintenance.prefs.activity.profile = super::background::Profile::Balanced;
        ws.set_maintenance_choice("settings-fetch-interval", "300", cx);
        assert_eq!(ws.maintenance.prefs.fetch_seconds, 300);
        assert_eq!(
            ws.maintenance.prefs.activity.profile,
            super::background::Profile::Custom
        );
        ws.set_maintenance_choice("settings-log-retention", "14", cx);
        assert_eq!(ws.maintenance.prefs.retention_days, 14);
        assert_eq!(ws.retention_options(30).len(), 6);
        let saved = ws.retention_options(45);
        assert!(saved
            .iter()
            .any(|o| o.value.as_ref() == "45" && o.label == "45 days"));
    });
}

#[gpui::test]
fn sleep_prevention_tracks_overlapping_agent_turns_and_releases_on_disable(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.maintenance.prefs.keep_awake = true;
        for thread in &workspace.threads {
            thread.chat.update(cx, |c, _| c.is_streaming = true);
        }
        workspace.update_sleep_prevention(cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.active_idle_sleep_preventions(), 1);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.threads[0]
            .chat
            .update(cx, |c, _| c.is_streaming = false);
        workspace.update_sleep_prevention(cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.active_idle_sleep_preventions(), 1);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.maintenance.prefs.keep_awake = false;
        workspace.update_sleep_prevention(cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.active_idle_sleep_preventions(), 0);
}
