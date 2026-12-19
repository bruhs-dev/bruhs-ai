#[gpui::test]
fn project_and_general_threads_use_fallback_only_until_a_provider_recovers(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |w, window, cx| {
        w.current_model = "gpt-5.4".into();
        w.choose_fallback_model("claude-sonnet-4-6", cx);
        w.provider_resets
            .insert("codex".into(), super::EpochMs::now().as_millis() + 60_000);
        assert_eq!(w.new_thread_defaults("/project").0, "claude-sonnet-4-6");
        w.new_general_thread(window, cx);
        assert_eq!(w.active_thread().unwrap().model_id, "claude-sonnet-4-6");
        w.provider_resets
            .insert("claude".into(), super::EpochMs::now().as_millis() + 60_000);
        assert_eq!(w.new_thread_defaults("/project").0, "gpt-5.4");
        w.provider_resets.insert("codex".into(), 1);
        assert_eq!(w.new_thread_defaults("/project").0, "gpt-5.4");
        assert_eq!(w.active_thread().unwrap().model_id, "claude-sonnet-4-6");
    });
}
