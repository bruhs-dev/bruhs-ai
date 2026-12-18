use super::Workspace;
#[gpui::test]
fn collapsing_a_checkout_keeps_other_folders_visible_and_search_reveals_matches(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    assert!(cx.debug_bounds("desktop-sidebar-view").is_none());
    workspace.update_in(cx, |w, window, cx| {
        w.open_settings(&super::super::OpenSettings, window, cx);
    });
    cx.run_until_parked();
    assert!(cx
        .debug_bounds("desktop-settings-row-sidebar-view")
        .is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |w, window, cx| {
        w.labs_sidebar.enabled = true;
        w.labs_sidebar.two_lines = true;
        let t = Workspace::create_thread_with_title(
            "Alpha".into(),
            "/other/alpha".into(),
            w.current_model.clone(),
            w.permission_mode,
            "Second alpha",
            window,
            cx,
        );
        w.threads.push(t);
        cx.notify();
    });
    cx.run_until_parked();
    for selector in [
        "desktop-sidebar-folder-/tmp/alpha",
        "desktop-sidebar-folder-/other/alpha",
    ] {
        assert!(cx.debug_bounds(selector).is_some());
    }
    let button = cx
        .debug_bounds("desktop-sidebar-folder-/tmp/alpha")
        .unwrap();
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update_in(cx, |w, window, cx| {
        assert!(w.snapshot(cx).labs_sidebar.collapsed.contains("/tmp/alpha"));
        assert!(!w.labs_sidebar.collapsed.contains("/other/alpha"));
        w.sidebar_search
            .update(cx, |input, cx| input.set_value("Alpha session", window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    workspace.update_in(cx, |w, _, cx| {
        let (_, id) = w
            .threads
            .iter()
            .enumerate()
            .find(|(_, t)| t.project_path == "/tmp/alpha")
            .unwrap();
        assert!(w
            .sidebar_viewport
            .borrow()
            .row_targets(id.chat.entity_id())
            .is_some());
        assert!(w.labs_sidebar.collapsed.contains("/tmp/alpha"));
        assert!(w.sidebar_search.read(cx).value().contains("Alpha"));
    });
}

#[gpui::test]
fn set_up_shows_while_a_lab_is_on_and_opens_its_page(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |w, window, cx| {
        w.labs_flags.simlock_hosts = false;
        w.open_settings(&super::super::OpenSettings, window, cx);
        w.set_settings_section(SettingsSection::Labs, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("labs-set-up-simlock-hosts").is_none());
    workspace.update(cx, |w, cx| {
        w.labs_flags.simlock_hosts = true;
        cx.notify();
    });
    cx.run_until_parked();
    let set_up = cx
        .debug_bounds("labs-set-up-simlock-hosts")
        .expect("Set up beside the switch that is on");
    cx.simulate_click(set_up.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update(cx, |w, _| {
        assert_eq!(w.settings_section, SettingsSection::Devices);
        assert!(w.settings_search_anchor.is_some());
    });
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn labs_search_finds_the_worktree_file_reuse_switch(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |w, window, cx| {
        w.open_settings(&super::super::OpenSettings, window, cx);
        w.settings_search.update(cx, |input, cx| {
            input.set_value("reuse worktree files", window, cx)
        });
        w.refresh_settings_search(cx);
        assert!(!w.settings_search_results.is_empty());
        w.open_settings_hit(0, window, cx);
        assert_eq!(w.settings_section, SettingsSection::Labs);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("labs-toggle-worktree-reuse").is_some());
}
