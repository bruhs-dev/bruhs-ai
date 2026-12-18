use super::*;

#[gpui::test]
async fn worktree_retention_commits_days_and_restores_scoped_rules(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch, quit, saved};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("state.json");
    let mut restart = cx.clone();
    let (ws, cx) = launch(cx, &file);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    ws.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Worktrees, cx);
    });
    let reveal = |ws: &mut Workspace,
                  label: &str,
                  w: &mut gpui::Window,
                  cx: &mut gpui::Context<'_, Workspace>| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value(label, w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    };
    ws.update_in(cx, |ws, w, cx| reveal(ws, "inactivity days", w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "settings-cleanup-inactive");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-cleanup-inactive-input");
    cx.simulate_keystrokes("up escape");
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, None)
    });
    click_debug_selector(cx, "settings-cleanup-inactive");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("13");
    cx.simulate_keystrokes("up up down enter");
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, Some(14))
    });
    click_debug_selector(cx, "settings-cleanup-inactive-decrease");
    ws.update_in(cx, |ws, w, cx| {
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", w, cx);
        ws.select_settings_option("settings-worktree-cleanup-mode", "custom", w, cx);
        reveal(ws, "thread settles", w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-cleanup-settled");
    click_debug_selector(cx, "settings-cleanup-settled");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("0");
    cx.simulate_keystrokes("enter");
    click_debug_selector(cx, "settings-cleanup-unchanged");
    saved(&ws, cx).await;
    quit(&ws, cx);
    let (ws, cx) = launch(&mut restart, &file);
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, Some(13));
        assert_eq!(ws.worktree_retention.settled_days, None);
        let prefs = ws.project_defaults["/tmp/alpha"]
            .worktree_retention
            .unwrap();
        assert!(prefs.unchanged);
        assert_eq!(prefs.settled_days, Some(0));
        assert_eq!(prefs.inactive_days, Some(13));
    });
}

#[gpui::test]
fn generator_setup_keeps_keyboard_focus_and_escape_returns_to_provider_settings(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("Model API connections", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-add");
    click_debug_selector(cx, "generator-custom");
    for _ in 0..14 {
        cx.simulate_keystrokes("tab");
        workspace.update_in(cx, |ws, w, cx| {
            let (start, _) = ws.generators.focus_bounds().expect("generator dialog open");
            assert!(start.contains_focused(w, cx));
        });
    }
    cx.simulate_keystrokes("escape");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.generators.focus_bounds().is_none());
        assert!(ws.settings_visible());
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Updates
        );
    });
}

#[gpui::test]
fn selecting_a_generator_secret_source_accepts_typing_and_validates_on_blur(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("Model API connections", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-add");
    workspace.update_in(cx, |ws, _, cx| {
        ws.vault_settings
            .read(cx)
            .secret_sources()
            .update(cx, |sources, cx| sources.add_test_source("test-source", cx));
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-key-source");
    click_debug_selector(cx, "generator-key-source-option-source:test-source");
    cx.simulate_input("invalid");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("generator-invalid-reference").is_some());
    cx.simulate_keystrokes("shift-tab cmd-a");
    cx.simulate_input("op://Team/Model/key");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("generator-invalid-reference").is_none());
}

#[gpui::test]
fn phone_network_is_visible_without_expanding_advanced(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Access, cx);
    });
    for width in [1280., 820., 462.] {
        cx.simulate_resize(gpui::size(px(width), px(860.)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("desktop-mobile-access").unwrap();
        for id in [
            "mobile-same-network",
            "mobile-remote",
            "mobile-custom",
            "mobile-start",
        ] {
            assert_rendered_bounds(cx, id);
            let item = cx.debug_bounds(id).unwrap();
            assert!(
                item.left() >= panel.left() && item.right() <= panel.right(),
                "{id} at {width}: {item:?} in {panel:?}"
            );
        }
        assert!(cx.debug_bounds("mobile-https-proxy").is_none());
    }
    click_debug_selector(cx, "mobile-custom");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-https-proxy");
    click_debug_selector(cx, "mobile-direct-tls");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-certificates");
    click_debug_selector(cx, "mobile-remote");
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-certificates").is_none());
    assert_rendered_bounds(cx, "mobile-remote-disclosure");
}

#[gpui::test]
fn remote_sync_phone_network_requires_explicit_selection(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(880.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Phone network", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-remote-disclosure").is_none());
    click_debug_selector(cx, "mobile-remote");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-remote-disclosure");
    assert_rendered_bounds(cx, "mobile-start");
    click_debug_selector(cx, "mobile-same-network");
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-remote-disclosure").is_none());
}

#[gpui::test]
fn settings_search_reveals_the_pairing_key_and_cancel_leaves_phone_access_off(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(880.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("Reset same-network key", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(ws.settings_section, SettingsSection::Access);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-access-phone-network");
    click_debug_selector(cx, "access-connect-reset");
    cx.run_until_parked();
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-start");
    assert_rendered_bounds(cx, "access-connect-reset");
}

#[gpui::test]
fn secret_provider_dialog_validates_fields_traps_focus_and_restores_the_trigger(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Vault, cx);
    });
    cx.run_until_parked();
    // Secret providers sit in a collapsed "Secret providers" disclosure.
    click_debug_selector(cx, "desktop-vault-sources");
    cx.run_until_parked();
    click_debug_selector(cx, "add-secret-provider");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-name-error").is_some());
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    cx.simulate_input("Personal");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("https://example.com");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-name-error").is_none());
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    // The bruhs host-default option is explicit. Switching back restores
    // both the typed account and its validation feedback.
    cx.simulate_keystrokes("tab space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_none());
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    cx.simulate_keystrokes("shift-tab");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("team.example");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_none());
    for key in ["tab", "tab", "tab", "shift-tab", "shift-tab", "shift-tab"] {
        cx.simulate_keystrokes(key);
        workspace.update_in(cx, |ws, window, cx| {
            let (dialog, _) = ws.active_modal_focus_bounds(cx);
            assert!(dialog.contains_focused(window, cx));
        });
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_none());
    workspace.read_with(cx, |ws, _| assert!(ws.settings_visible()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_some());
}

#[gpui::test]
fn secret_variable_check_tracks_valid_input_and_disappears_on_cancel(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Vault, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, cx| {
        ws.vault_settings
            .read(cx)
            .secret_sources()
            .update(cx, |sources, cx| {
                sources.add_test_source("variable-check-fixture", cx);
                sources.add_test_source("variable-check-other", cx);
            });
    });
    cx.run_until_parked();
    // Secret providers sit in a collapsed "Secret providers" disclosure.
    click_debug_selector(cx, "desktop-vault-sources");
    cx.run_until_parked();
    click_debug_selector(cx, "bind-source-variable-check-fixture");
    cx.simulate_input("invalid");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-reference-error").is_some());
    assert!(cx.debug_bounds("secret-variable-check").is_none());
    cx.simulate_keystrokes("shift-tab cmd-a");
    cx.simulate_input("op://Team/Model/key");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-reference-error").is_none());
    assert!(cx.debug_bounds("secret-variable-check-ready").is_some());
    click_debug_selector(cx, "secret-variable-source");
    click_debug_selector(cx, "secret-variable-source-option-variable-check-other");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check").is_none());
    cx.simulate_input("op://Other/Model/key");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check-ready").is_some());
    click_debug_selector(cx, "cancel-secret-source");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check").is_none());
}
