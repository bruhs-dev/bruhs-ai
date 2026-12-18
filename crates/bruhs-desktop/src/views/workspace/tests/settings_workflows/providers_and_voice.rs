use super::*;

#[gpui::test]
fn settings_browser_labs_access_environments_and_devices_persist_across_relaunch(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        // Track 1: Browser recording & floating preview
        ws.set_settings_section(SettingsSection::Browser, cx);
        ws.select_settings_option("settings-browser-recording-frame-rate", "60", w, cx);
        let prefs = cx.default_global::<crate::views::browser_preferences::BrowserPreferences>();
        prefs.recording_show_key_presses = true;
        prefs.recording_show_mouse_presses = true;
        prefs.auto_show_floating_preview = false;
        let saved_browser = ws
            .snapshot(cx)
            .browser_preferences
            .expect("browser recording settings persisted");
        assert_eq!(saved_browser.effective_recording_frame_rate(), 60);
        assert!(saved_browser.recording_show_key_presses);
        assert!(saved_browser.recording_show_mouse_presses);
        assert!(!saved_browser.auto_show_floating_preview);
        assert_eq!(saved_browser.recording_preferences().frame_rate, 60);

        // Track 2: Labs + Access identity
        ws.set_settings_section(SettingsSection::Labs, cx);
        ws.labs_flags.guest_links = false;
        ws.labs_flags.simlock_hosts = true;
        ws.set_settings_section(SettingsSection::Access, cx);
        ws.select_settings_option("settings-environment-icon", "studio", w, cx);
        ws.access_preferences.require_device_approval = false;
        ws.access_preferences.hold_webhooks_while_offline = true;

        // Track 3: Connections load balancing & pull request sharing
        ws.set_settings_section(SettingsSection::Environments, cx);
        ws.environment_sharing.load_balancing_enabled = true;
        ws.environment_sharing.step_weight("local".into(), 50);
        ws.environment_sharing.pull_request_sharing = true;
        assert_eq!(ws.environment_sharing.weight_for("local"), 150);
        assert_eq!(
            ws.environment_sharing
                .select_weighted_target(&[("local", 0.5), ("remote", 0.6)])
                .as_deref(),
            Some("local")
        );

        // Track 4: Devices durable policy & Simlock source
        ws.set_settings_section(SettingsSection::Devices, cx);
        ws.select_settings_option("settings-device-policy", "persistent", w, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "device-add-simlock");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.simlock_label_input
            .update(cx, |input, cx| input.set_value("Lab Studio", w, cx));
        ws.simlock_origin_input.update(cx, |input, cx| {
            input.set_value("https://gateway.example.ts.net:4700", w, cx)
        });
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "device-save-simlock");
    cx.run_until_parked();

    // Verify full snapshot JSON round-trips cleanly.
    let json = workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.device_preferences.simlock_hosts.len(), 1);
        assert_eq!(ws.device_preferences.simlock_hosts[0].label, "Lab Studio");
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize persisted state")
    });
    let restored: super::super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize persisted state");
    assert_eq!(
        restored
            .browser_preferences
            .as_ref()
            .expect("browser prefs")
            .recording_frame_rate,
        60
    );
    assert!(!restored.labs_flags.guest_links);
    assert!(restored.labs_flags.simlock_hosts);
    assert_eq!(restored.access_preferences.environment_icon, "studio");
    assert!(!restored.access_preferences.require_device_approval);
    assert!(restored.access_preferences.hold_webhooks_while_offline);
    assert!(restored.environment_sharing.load_balancing_enabled);
    assert!(restored.environment_sharing.pull_request_sharing);
    assert_eq!(restored.device_preferences.policy.key(), "persistent");
    assert_eq!(restored.device_preferences.simlock_hosts.len(), 1);
}

#[gpui::test]
fn voice_picker_persists_a_preference_and_search_reveals_cleanup(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("test microphone", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Voice
        );
        ws.select_settings_option("settings-voice-microphone", "device:USB", w, cx);
        assert_eq!(
            ws.snapshot(cx)
                .dictation_prefs
                .unwrap()
                .ordered_microphones(),
            [Some("USB".into()), None]
        );
        ws.select_settings_option("settings-voice-microphone", "default", w, cx);
        assert_eq!(ws.dictation_prefs.ordered_microphones(), [None]);
        ws.settings_search
            .update(cx, |f, cx| f.set_value("Remove filler words", w, cx));
        ws.refresh_settings_search(cx);
        assert!(!ws.settings_search_results.is_empty());
        ws.open_settings_hit(0, w, cx);
        assert!(ws.settings_advanced.contains("voice-cleanup"));
    });
}

#[gpui::test]
fn voice_env_shared_favorites_builtin_presets_and_offline_webhooks(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);

        // Voice cross-environment transcription destination
        ws.set_settings_section(SettingsSection::Voice, cx);
        ws.select_settings_option("settings-voice-environment", "studio-host-1", w, cx);
        assert_eq!(
            ws.dictation_prefs.transcription_environment.as_deref(),
            Some("studio-host-1")
        );

        // Environments shared favorite models toggle
        ws.set_settings_section(SettingsSection::Environments, cx);
        assert!(ws.environment_sharing.share_favorite_models);
        ws.environment_sharing.share_favorite_models = false;
        ws.sync_linked_model_favorites(cx);

        // Scheduled tasks offline webhook toggle synced with Access
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx);
        ws.access_preferences.hold_webhooks_while_offline = true;

        // Named built-in provider instance preset pre-populates command & config dir env var
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.open_provider_editor(None, w, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "acp-preset-claude");
    cx.run_until_parked();

    let json = workspace.read_with(cx, |ws, cx| {
        let (name, id, command, vars) = ws
            .provider_editor
            .as_ref()
            .expect("provider editor remains open after preset")
            .draft_summary(cx);
        assert_eq!(name, "Claude Work");
        assert_eq!(id, "claude-work");
        assert_eq!(command, "claude");
        assert!(vars.iter().any(|var| var == "CLAUDE_CONFIG_DIR"));
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize persisted state")
    });
    let restored: super::super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize persisted state");
    let mut dictation = restored.dictation_prefs.expect("dictation prefs persisted");
    assert_eq!(
        dictation.transcription_environment.as_deref(),
        Some("studio-host-1")
    );
    assert!(!restored.environment_sharing.share_favorite_models);
    assert!(restored.access_preferences.hold_webhooks_while_offline);

    // Restoring dictation defaults clears remote transcription environment
    dictation.restore_defaults();
    assert!(dictation.transcription_environment.is_none());
}

#[gpui::test]
fn relay_simlock_and_guest_links_enforcement(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Access, cx);
        ws.access_preferences.publish_agent_activity = true;
        ws.access_preferences.preview_tunnel = false;
        ws.access_preferences.relay_url = "https://relay.bruhs.example".into();
        let relay = ws.access_preferences.to_relay_config();
        assert!(relay.enabled);
        assert!(relay.validate().is_ok());

        ws.set_settings_section(SettingsSection::Labs, cx);
        ws.labs_flags.guest_links = false;
        ws.sync_linked_labs_flags(cx);

        ws.set_settings_section(SettingsSection::Devices, cx);
        ws.select_settings_option("settings-device-policy", "off", w, cx);
        assert_eq!(
            ws.device_preferences.policy.to_wire(),
            bruhs_models::environment_parity::DeviceAccessPolicy::Off
        );
        cx.notify();
    });
    cx.run_until_parked();

    let json = workspace.read_with(cx, |ws, cx| {
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize state")
    });
    let restored: super::super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize state");
    assert!(restored.access_preferences.publish_agent_activity);
    assert!(!restored.access_preferences.preview_tunnel);
    assert_eq!(
        restored.access_preferences.relay_url,
        "https://relay.bruhs.example"
    );
    assert!(!restored.labs_flags.guest_links);
    assert_eq!(restored.device_preferences.policy.key(), "off");
}

#[cfg(unix)]
#[gpui::test]
fn settings_providers_card_offers_inline_install_and_sign_in_actions(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::SettingsSection;
    use bruhs_core::agent::health::{ProviderHealth, Status};
    use std::os::unix::fs::PermissionsExt;

    cx.executor().allow_parking();
    let dir = bruhs_os::temp::tempdir().expect("fixture dir");
    let state = dir.path().join("signed-in");
    let script = dir.path().join("codex");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n'--version ') echo 'codex 0.1.0' ;;\n'login status') if [ -f '{state}' ]; then echo 'Logged in using ChatGPT'; else echo 'Not logged in'; exit 1; fi ;;\n'login ') /usr/bin/touch '{state}' ;;\n*) exit 99 ;;\nesac\n",
            state = state.display(),
        ),
    )
    .expect("write codex fixture");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("chmod codex fixture");

    let (workspace, visual, _, _) = thread_menu_workspace(cx);
    visual.simulate_resize(gpui::size(gpui::px(1200.0), gpui::px(900.0)));
    workspace.update_in(visual, |ws, w, cx| {
        cx.set_global(crate::views::chat::CodexProbe(Some(
            script.to_string_lossy().into_owned(),
        )));
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.health_check = None;
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedIn),
            ProviderHealth::new(AgentProvider::Codex, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::Cursor, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::Antigravity, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::OpenCode, Status::Installed),
        ]);
        ws.sync_chat_provider_health(cx);
        cx.notify();
    });
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    for (name, logo) in [
        (
            "provider-health-name-claude",
            "desktop-provider-logo-claude",
        ),
        ("provider-health-name-codex", "desktop-provider-logo-codex"),
    ] {
        let name = rendered_bounds(visual, name);
        let logo = rendered_bounds(visual, logo);
        assert!(logo.right() < name.left());
        assert!((logo.center().y - name.center().y).abs() <= px(1.0));
    }

    assert!(visual.debug_bounds("provider-install-claude").is_none());
    assert!(visual.debug_bounds("provider-sign-in-claude").is_none());
    for (select, install, guide) in [
        (
            "provider-select-cursor",
            "provider-install-cursor",
            "provider-guide-cursor",
        ),
        (
            "provider-select-antigravity",
            "provider-install-antigravity",
            "provider-guide-antigravity",
        ),
    ] {
        click_debug_selector(visual, select);
        visual.run_until_parked();
        assert!(visual.debug_bounds(install).is_some());
        assert!(visual.debug_bounds(guide).is_some());
    }
    click_debug_selector(visual, "provider-select-codex");
    visual.run_until_parked();
    let install_codex = visual
        .debug_bounds("provider-install-codex")
        .expect("Install button for missing Codex");
    let guide_codex = visual
        .debug_bounds("provider-guide-codex")
        .expect("Install guide for missing Codex");
    assert!(guide_codex.right() < install_codex.left());
    assert!(visual.debug_bounds("provider-sign-in-cursor").is_none());
    assert!(visual.debug_bounds("provider-sign-in-opencode").is_none());

    // Clicking Install from Settings closes Settings and opens the prefilled terminal drawer.
    visual.simulate_click(install_codex.center(), gpui::Modifiers::default());
    visual.run_until_parked();
    workspace.read_with(visual, |ws, cx| {
        assert!(!ws.settings_visible());
        assert!(ws.terminal_drawer_open);
        assert!(ws.terminal_panel.read(cx).has_sessions());
    });

    // Return to Settings with Codex installed but signed out, and sign in inline.
    workspace.update_in(visual, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.health_check = None;
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedIn),
            ProviderHealth::new(AgentProvider::Codex, Status::SignedOut),
        ]);
        cx.notify();
    });
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let sign_in_codex = visual
        .debug_bounds("provider-sign-in-codex")
        .expect("Sign in button for signed-out Codex");
    visual.simulate_click(sign_in_codex.center(), gpui::Modifiers::default());

    for _ in 0..500 {
        visual.run_until_parked();
        let done = workspace.read_with(visual, |ws, cx| {
            !ws.provider_sign_in_pending.contains(&AgentProvider::Codex)
                && ws
                    .active_thread()
                    .is_some_and(|thread| thread.chat.read(cx).is_codex_authenticated())
        });
        if done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    workspace.read_with(visual, |ws, cx| {
        assert!(!ws.provider_sign_in_pending.contains(&AgentProvider::Codex));
        assert!(
            ws.active_thread()
                .is_some_and(|thread| thread.chat.read(cx).is_codex_authenticated()),
            "open thread learns Codex sign-in from Settings"
        );
    });
}

#[gpui::test]
fn compact_providers_keep_the_selected_settings_in_view(cx: &mut gpui::TestAppContext) {
    use super::super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(640.), px(480.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "provider-select-claude");
    assert_no_rendered_bounds(cx, "desktop-role");
    click_debug_selector(cx, "settings-provider-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "settings-provider-picker-option-codex");
    cx.run_until_parked();
    assert!(rendered_bounds(cx, "settings-health-codex").bottom() < px(440.));
    assert_no_rendered_bounds(cx, "settings-health-claude");
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-provider-picker");
    assert_rendered_bounds(cx, "provider-select-codex");
    assert_rendered_bounds(cx, "settings-health-codex");
    click_debug_selector(cx, "desktop-settings-role-new");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-role");
    cx.simulate_input("Writer");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert_eq!(ws.roles.roles[0].name, "Writer"));
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_profile_name_submits_on_enter_and_clears_stale_errors(cx: &mut gpui::TestAppContext) {
    use crate::views::browser_preferences::BrowserPreferences;
    if !objc2::available!(macos = 14.0) {
        return;
    }
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Browser, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "browser-add-profile");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "browser-profile-error");
    click_debug_selector(cx, "browser-profile-name");
    cx.simulate_input("Work");
    press_key(cx, "enter");
    cx.run_until_parked();
    workspace.read_with(cx, |_, cx| {
        let prefs = BrowserPreferences::get(cx);
        assert_eq!(prefs.profiles.len(), 1);
        assert_eq!(prefs.profiles[0].name, "Work");
    });
    cx.simulate_input("work");
    press_key(cx, "enter");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "browser-profile-error");
    cx.simulate_input(" 2");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "browser-profile-error");
    click_debug_selector(cx, "browser-add-profile");
    cx.run_until_parked();
    workspace.read_with(cx, |_, cx| {
        assert_eq!(BrowserPreferences::get(cx).profiles.len(), 2)
    });
}

#[gpui::test]
fn devices_separate_local_access_from_simlock_settings(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("Android emulator", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Devices
        );
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-agent-device-access");
    assert_rendered_bounds(cx, "device-settings-scan");
    assert_no_rendered_bounds(cx, "settings-device-sources");
    assert_no_rendered_bounds(cx, "settings-row-device-policy");
    workspace.update(cx, |ws, cx| {
        ws.labs_flags.simlock_hosts = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-row-device-policy");
    assert_rendered_bounds(cx, "device-add-simlock");
}
