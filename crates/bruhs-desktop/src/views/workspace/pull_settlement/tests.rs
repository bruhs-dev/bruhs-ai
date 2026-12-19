use super::{BranchPullLookup, Duration, Instant};

#[gpui::test]
fn observations_respect_project_overrides_and_manual_restore(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general, code) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |w, _, cx| {
        let path = "/tmp/alpha";
        w.active_thread_id = Some(general);
        w.unread_thread_ids.remove(&code);
        let idx = w.threads.iter().position(|t| t.id == code).unwrap();
        w.threads[idx].branch = Some("feature".into());
        w.settings_project_scope = path.to_owned();
        w.idle_settle_days = 3;
        w.choose_pull_policy("settings-keep-pull", "on", cx);
        w.choose_pull_policy("settings-settle-merged", "on", cx);
        let result = |state: &str| BranchPullLookup {
            signed_in: true,
            error: None,
            pull: Some(bruhs_core::pulls::PullRef {
                number: 42,
                title: String::new(),
                url: String::new(),
                state: state.to_owned(),
            }),
        };
        let first = Instant::now();
        let later = first + Duration::from_secs(1);
        w.observe_thread_pull(&code, path, "feature", &result("open"), first, cx);
        assert_eq!(w.thread_settle_delay(&w.threads[idx], cx), None);
        w.observe_thread_pull(&code, path, "feature", &result("merged"), later, cx);
        assert!(w.threads[idx].settled);
        assert!(w.snapshot(cx).known_thread_pulls[&code].handled);
        w.toggle_settled_by_id(&code, cx);
        w.observe_thread_pull(&code, path, "feature", &result("open"), first, cx);
        w.observe_thread_pull(&code, path, "feature", &result("merged"), later, cx);
        assert!(!w.threads[idx].settled);
        assert_eq!(w.thread_settle_delay(&w.threads[idx], cx), None);
        let activity = w.threads[idx].updated_at_ms.as_millis();
        w.threads[idx].updated_at_ms = bruhs_models::EpochMs::new(activity + 1).unwrap();
        assert!(w.thread_settle_delay(&w.threads[idx], cx).is_some());
        w.observe_thread_pull(&code, "/other", "feature", &result("closed"), later, cx);
        assert_eq!(w.known_thread_pulls[&code].state, "merged");
        w.choose_pull_policy("settings-settle-merged", "inherit", cx);
        w.observe_thread_pull(&code, path, "feature", &result("closed"), later, cx);
        assert!(w.threads[idx].settled);
    });
}
