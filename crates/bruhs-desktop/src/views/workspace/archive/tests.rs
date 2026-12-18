#[gpui::test]
fn filter_matches_project_and_title_and_survives_a_restore(cx: &mut gpui::TestAppContext) {
    use super::super::{OpenSettings, SettingsSection, Workspace};
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    let id = workspace.update_in(cx, |ws, window, cx| {
        let mut last = String::new();
        for title in ["One", "Two", "Three", "Four", "Five", "Café layout"] {
            let thread = Workspace::create_thread_with_title(
                "Atlas".into(),
                "/tmp/atlas".into(),
                ws.current_model.clone(),
                ws.permission_mode,
                title,
                window,
                cx,
            );
            last = thread.id.clone();
            ws.threads.push(thread);
            ws.archive_thread(&last, cx);
        }
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(SettingsSection::Archived, cx);
        last
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-archive-filter").is_some());
    workspace.update_in(cx, |ws, window, cx| {
        ws.archive_filter
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("CAFE atlas");
    cx.run_until_parked();
    let selector = Box::leak(format!("settings-restore-thread-{id}").into_boxed_str());
    let restore = cx.debug_bounds(selector).expect("matching thread").center();
    cx.simulate_click(restore, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-archive-no-match").is_some());
    assert!(cx.debug_bounds("settings-archive-filter").is_some());
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.archived_threads.len(), 5);
        assert!(ws.threads.iter().any(|t| t.id == id));
        ws.archive_filter
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-archive-filter").is_none());
    assert!(cx.debug_bounds("settings-archive-no-match").is_none());
    assert!(workspace.read_with(cx, |ws, _| ws.settings_visible()));
}

#[gpui::test]
fn deleting_one_archive_honors_confirmation_and_preserves_restored_threads(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, first, second) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |w, window, cx| {
        w.archive_thread(&first, cx);
        w.archive_thread(&second, cx);
        w.request_archived_delete(&first, window, cx);
    });
    super::super::tests::click_prompt_button(cx, 0);
    cx.run_until_parked();
    workspace.update_in(cx, |w, window, cx| {
        assert_eq!(w.snapshot(cx).archived_threads.len(), 2);
        w.request_archived_delete(&first, window, cx);
        w.restore_archived_thread(&first, window, cx);
    });
    super::super::tests::click_prompt_button(cx, 1);
    cx.run_until_parked();
    workspace.update_in(cx, |w, window, cx| {
        assert!(w.threads.iter().any(|t| t.id == first));
        w.request_archived_delete(&second, window, cx);
    });
    super::super::tests::click_prompt_button(cx, 1);
    cx.run_until_parked();
    workspace.update_in(cx, |w, _, cx| {
        assert!(w.snapshot(cx).archived_threads.is_empty())
    });
}
