use super::*;

#[gpui::test]
fn advanced_hover_follows_the_provider_card(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(860.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    assert_hover_corners(cx, "provider-health-advanced", 0., 13.);
    click_debug_selector(cx, "provider-health-advanced");
    cx.run_until_parked();
    assert_hover_corners(cx, "provider-health-advanced", 0., 0.);
}

#[gpui::test]
fn desktop_update_pills_dialog_and_settings_should_match_web(cx: &mut gpui::TestAppContext) {
    use bruhs_models::updates::{AppUpdateState, RunOutcome, RunPhase};
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });
    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    let seed = |cx: &mut gpui::VisualTestContext, report| {
        workspace.update_in(cx, |workspace, _window, cx| {
            workspace
                .updates
                .update(cx, |updates, cx| updates.set_report_for_test(report, cx));
        });
        cx.run_until_parked();
    };

    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-sidebar-update");
    seed(
        cx,
        update_report(("0.166.0", "0.166.0"), AppUpdateState::UpToDate, vec![]),
    );
    assert_no_rendered_bounds(cx, "desktop-sidebar-update");

    assert_no_rendered_bounds(cx, "desktop-sidebar-check-updates");

    // Updating Codex requires confirmation.
    seed(
        cx,
        update_report(("0.166.0", "0.167.0"), AppUpdateState::Behind, vec![]),
    );
    assert_no_rendered_bounds(cx, "desktop-sidebar-check-updates");
    click_debug_selector(cx, "desktop-sidebar-update");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-update-confirm");
    assert_hover_corners(cx, "desktop-update-confirm-provider-codex", 0.0, 7.0);
    let label = rendered_bounds(cx, "desktop-settings-row-update-app-label");
    let control = rendered_bounds(cx, "desktop-settings-row-update-app-control");
    assert!(
        control.top() >= label.bottom(),
        "version and actions should stack in the update dialog"
    );
    click_debug_selector(cx, "desktop-update-confirm-cancel");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.modal_focus.restart_sidebar.is_focused(window))
    });
    keys::press(cx, "enter");
    assert_rendered_bounds(cx, "desktop-update-confirm");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.modal_focus.restart_sidebar.is_focused(window))
    });

    assert_no_rendered_bounds(cx, "desktop-update-confirm");
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace
            .updates
            .read(cx)
            .report
            .as_ref()
            .unwrap()
            .runs
            .is_empty());
    });

    // Provider-only and desktop-only updates both expose the desktop status in the modal.
    for (provider, app, can_update_providers) in [
        (("0.166.0", "0.167.0"), AppUpdateState::UpToDate, true),
        (("0.167.0", "0.167.0"), AppUpdateState::Behind, false),
    ] {
        let mut report = update_report(provider, app, vec![]);
        if can_update_providers {
            let mut claude = report.providers[0].clone();
            claude.latest = Some("2.1.320".into());
            report.providers[0] = claude.settle();
        }
        seed(cx, report);
        click_debug_selector(cx, "desktop-sidebar-update");
        cx.run_until_parked();
        let app = rendered_bounds(cx, "desktop-update-confirm-app");
        if can_update_providers {
            assert_rendered_bounds(cx, "desktop-update-confirm-run");
            let providers = rendered_bounds(cx, "desktop-update-confirm-providers");
            assert!(providers.contains(&app.center()));
            assert!(
                app.bottom() <= rendered_bounds(cx, "desktop-update-confirm-provider-claude").top()
            );
            assert_no_rendered_bounds(cx, "desktop-update-confirm-command-codex");
            assert_no_rendered_bounds(cx, "desktop-update-confirm-command-claude");
            assert_hover_corners(cx, "desktop-update-confirm-provider-claude", 0.0, 0.0);
            assert_hover_corners(cx, "desktop-update-confirm-provider-codex", 0.0, 7.0);

            click_debug_selector(cx, "desktop-update-confirm-provider-claude");
            let claude_command = rendered_bounds(cx, "desktop-update-confirm-command-claude");
            assert!(
                claude_command.bottom()
                    <= rendered_bounds(cx, "desktop-update-confirm-provider-codex").top()
            );
            assert_no_rendered_bounds(cx, "desktop-update-confirm-command-codex");

            click_debug_selector(cx, "desktop-update-confirm-provider-codex");
            let codex_command = rendered_bounds(cx, "desktop-update-confirm-command-codex");
            assert_hover_corners(cx, "desktop-update-confirm-provider-codex", 0.0, 0.0);
            assert!(
                codex_command.bottom()
                    <= rendered_bounds(cx, "desktop-update-confirm-providers").bottom()
            );
            keys::press(cx, "space");
            assert_no_rendered_bounds(cx, "desktop-update-confirm-command-codex");
            assert_rendered_bounds(cx, "desktop-update-confirm-command-claude");

            hover_debug_selector(cx, "desktop-update-session-info");
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(500));
            cx.run_until_parked();
            assert_rendered_bounds(cx, "tooltip-bubble");

            workspace.update_in(cx, |ws, window, cx| ws.modal_focus.close.focus(window, cx));
            cx.run_until_parked();
            keys::press(cx, "shift-tab");
            workspace.update_in(cx, |ws, window, _| {
                assert!(ws.modal_focus.update_session_info.is_focused(window));
            });
            assert_rendered_bounds(cx, "tooltip-bubble");
            keys::press(cx, "tab");
            assert_no_rendered_bounds(cx, "tooltip-bubble");
        } else {
            assert_no_rendered_bounds(cx, "desktop-update-confirm-run");
            assert_no_rendered_bounds(cx, "desktop-update-session-info");
        }
        click_debug_selector(cx, "desktop-update-confirm-cancel");
        cx.run_until_parked();
    }
    seed(
        cx,
        update_report(("0.166.0", "0.167.0"), AppUpdateState::Behind, vec![]),
    );

    // Settings rows: Update now and its copy button, the app command.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "provider-select-codex");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-settings-row-update-checks");
    assert_no_rendered_bounds(cx, "desktop-settings-row-update-claude");
    assert_no_rendered_bounds(cx, "desktop-settings-row-update-codex");
    assert_rendered_bounds(cx, "desktop-settings-update-codex");
    assert_rendered_bounds(cx, "desktop-settings-copy-codex");
    assert_no_rendered_bounds(cx, "desktop-settings-update-claude");
    assert_no_rendered_bounds(cx, "desktop-settings-update-command");
    assert_no_rendered_bounds(cx, "desktop-settings-update-compat");

    // A known-broken Codex warns on its card.
    seed(
        cx,
        update_report(("0.43.0", "0.43.0"), AppUpdateState::UpToDate, vec![]),
    );
    assert_rendered_bounds(cx, "desktop-settings-update-compat");

    // A run in progress shows its step on the card and in the sidebar.
    seed(
        cx,
        update_report(
            ("0.166.0", "0.167.0"),
            AppUpdateState::UpToDate,
            vec![update_run(7, RunPhase::Installing, None)],
        ),
    );
    assert_rendered_bounds(cx, "desktop-settings-update-progress");
    assert_no_rendered_bounds(cx, "desktop-settings-update-codex");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.close_transient_surfaces();
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-sidebar-update");
    // Like theme `.spinner`, its loader slows to 1.2s a turn with reduced
    // motion (the default until the system says otherwise) rather than
    // stopping, and turns every 600ms with full motion.
    assert_rendered_bounds(cx, "desktop-sidebar-update-spinner-reduced");
    workspace.update_in(cx, |_workspace, _window, cx| {
        crate::motion::set_reduced_motion(false, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-sidebar-update-spinner-animated");
    assert_no_rendered_bounds(cx, "desktop-sidebar-update-spinner-reduced");
    workspace.update_in(cx, |_workspace, _window, cx| {
        crate::motion::set_reduced_motion(true, cx);
        cx.notify();
    });

    // A failed run stays until dismissed.
    seed(
        cx,
        update_report(
            ("0.166.0", "0.167.0"),
            AppUpdateState::UpToDate,
            vec![update_run(7, RunPhase::Finished, Some(RunOutcome::Failed))],
        ),
    );
    assert_rendered_bounds(cx, "desktop-sidebar-update-dismiss");
    click_debug_selector(cx, "desktop-sidebar-update-dismiss");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, cx| {
        assert!(workspace.updates.read(cx).dismissed.contains(&7));
    });
    // Dismissed, it falls back to Update (Codex is still behind).
    assert_no_rendered_bounds(cx, "desktop-sidebar-update-dismiss");
    assert_rendered_bounds(cx, "desktop-sidebar-update");

    // Only the app behind: the pill opens Settings → Updates, where the
    // dismissed failure is still on the card.
    seed(
        cx,
        update_report(
            ("0.167.0", "0.167.0"),
            AppUpdateState::RebuildNeeded,
            vec![update_run(7, RunPhase::Finished, Some(RunOutcome::Failed))],
        ),
    );
    click_debug_selector(cx, "desktop-sidebar-update");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.settings_visible());
        assert_eq!(
            workspace.settings_section,
            super::super::SettingsSection::About
        );
    });
    assert_rendered_bounds(cx, "desktop-settings-update-command");

    assert_no_rendered_bounds(cx, "desktop-settings-row-updates-status");
    assert_no_rendered_bounds(cx, "desktop-settings-updates-check-now");
}

#[gpui::test]
fn settings_combined_update_requires_confirmation_and_returns_to_settings(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::updates_ui::AppInstall;
    use bruhs_models::updates::AppUpdateState;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.updates.update(cx, |u, cx| {
            u.bundle = Some("Fixture.app".into());
            u.install = AppInstall::Ready {
                version: "0.2.0".into(),
                staged: "Staged.app".into(),
                restart_error: None,
            };
            u.set_report_for_test(
                update_report(("0.166.0", "0.167.0"), AppUpdateState::Behind, vec![]),
                cx,
            );
        });
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-settings-updates-update-all");
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.modal_focus.update_cancel.is_focused(window))
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.settings_visible());
        assert!(ws.modal_focus.update_all.is_focused(window));
    });
    click_debug_selector(cx, "desktop-settings-updates-update-all");
    assert_rendered_bounds(cx, "desktop-update-confirm-run");
    assert_rendered_bounds(cx, "desktop-combined-update-table");
    assert_rendered_bounds(cx, "desktop-settings-row-update-app");
    assert_rendered_bounds(cx, "desktop-update-confirm-app");
    assert_rendered_bounds(cx, "desktop-update-select-bruhs");
    click_debug_selector(cx, "desktop-combined-update-details");
    assert_no_rendered_bounds(cx, "desktop-update-confirm-app");
    click_debug_selector(cx, "desktop-combined-update-details");
    assert_rendered_bounds(cx, "desktop-update-confirm-app");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.settings_visible());
        assert!(ws.modal_focus.update_all.is_focused(window));
        assert!(ws.updates.read(cx).report.as_ref().unwrap().runs.is_empty());
    });
    workspace.update_in(cx, |ws, _, cx| {
        ws.meetings_hub.update(cx, |hub, cx| {
            hub.show_update_notice("Restart deferred.".into(), false, cx);
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-hub-notice-dismiss");
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.settings_visible());
        assert!(ws.meetings_hub.read(cx).notice.is_none());
        assert!(ws.modal_start_focus_handle.is_focused(window));
    });
}

/// A downloaded release prompts to restart. Later closes the confirmation.
#[gpui::test]
fn desktop_restart_to_update_should_confirm_first(cx: &mut gpui::TestAppContext) {
    use bruhs_models::updates::AppUpdateState;
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        let state = DesktopState::new().expect("desktop state should initialize");
        cx.set_global(state);
    });
    let workspace_cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::new(RefCell::new(None));
    let workspace_for_window = workspace_cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *workspace_for_window.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = workspace_cell
        .borrow()
        .clone()
        .expect("workspace entity should be captured");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.updates.update(cx, |updates, cx| {
            let mut report = update_report(("0.167.0", "0.167.0"), AppUpdateState::Behind, vec![]);
            report.app.release = Some(bruhs_models::updates::ReleaseUpdate {
                current_version: "0.1.0".into(),
                latest_version: Some("0.2.0".into()),
                release_url: None,
                download_url: None,
                sha256: None,
            });
            updates.set_report_for_test(report, cx);
            updates.install = super::super::updates_ui::AppInstall::Ready {
                version: "0.2.0".into(),
                staged: std::path::PathBuf::from("/nonexistent/Bruhs.app"),
                restart_error: None,
            };
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-update");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-restart-confirm");
    click_debug_selector(cx, "desktop-restart-confirm-later");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-restart-confirm");
    // A staged app and an outdated provider share the sidebar dialog.
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.updates.update(cx, |updates, cx| {
            let mut report = updates.report.clone().expect("release report");
            report.providers =
                update_report(("0.166.0", "0.167.0"), AppUpdateState::Behind, vec![]).providers;
            updates.set_report_for_test(report, cx);
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-update");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-update-confirm-run");
    assert_rendered_bounds(cx, "desktop-settings-restart-update");
    click_debug_selector(cx, "desktop-update-confirm-cancel");
    cx.run_until_parked();
    // Still offered from the sidebar and Settings.
    assert_rendered_bounds(cx, "desktop-sidebar-update");
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::About, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-restart-update");
    // The version's changelog entry sits beside Restart.
    assert_rendered_bounds(cx, "desktop-settings-release-notes");
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.set_settings_section(super::super::SettingsSection::About, cx);
        workspace.select_settings_option("settings-update-track", "nightly", window, cx);
        assert_eq!(
            workspace.snapshot(cx).update_track,
            Some(super::super::updates_ui::UpdateTrack::Nightly)
        );
        assert!(matches!(
            workspace.updates.read(cx).install,
            super::super::updates_ui::AppInstall::Idle
        ));
        assert!(workspace.updates.read(cx).report.is_none());
    });
}

#[gpui::test]
fn desktop_update_dialog_displays_native_package_download_states(cx: &mut gpui::TestAppContext) {
    use super::super::updates_ui::AppInstall;
    use bruhs_core::updates::release::{StageProgress, UpdatePackage};
    use bruhs_models::updates::{AppUpdateState, ReleaseUpdate};

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let updates = workspace.read_with(cx, |workspace, _| workspace.updates.clone());
    let mut report = update_report(("0.167.0", "0.167.0"), AppUpdateState::Behind, vec![]);
    report.app.command = None;
    report.app.release = Some(ReleaseUpdate {
        current_version: "0.3.0".into(),
        latest_version: Some("0.4.0".into()),
        release_url: Some("https://example.invalid/releases".into()),
        download_url: Some("https://example.invalid/package".into()),
        sha256: Some("0".repeat(64)),
    });
    for package in [
        UpdatePackage::WindowsInstaller,
        UpdatePackage::DebianPackage,
    ] {
        updates.update(cx, |updates, cx| {
            updates.bundle = None;
            updates.package = Some(package);
            updates.install = AppInstall::Idle;
            updates.set_report_for_test(report.clone(), cx);
        });
        cx.run_until_parked();
        click_debug_selector(cx, "desktop-sidebar-update");
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-settings-download-package");
        assert_no_rendered_bounds(cx, "desktop-settings-release-download");

        updates.update(cx, |updates, cx| {
            updates.install = AppInstall::Staging {
                version: "0.4.0".into(),
                progress: StageProgress::Verifying,
            };
            cx.notify();
        });
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-settings-update-progress");
        assert_no_rendered_bounds(cx, "desktop-settings-download-package");

        updates.update(cx, |updates, cx| {
            updates.install = AppInstall::PackageSaved {
                version: "0.4.0".into(),
                path: package.asset_name().into(),
            };
            cx.notify();
        });
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-settings-show-update-package");
        assert_no_rendered_bounds(cx, "desktop-settings-restart-update");
        click_debug_selector(cx, "desktop-update-confirm-cancel");
        cx.run_until_parked();
    }
    updates.update(cx, |updates, cx| {
        report.app.release.as_mut().unwrap().sha256 = None;
        updates.install = AppInstall::Idle;
        updates.set_report_for_test(report, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-update");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-release-download");
    assert_no_rendered_bounds(cx, "desktop-settings-download-package");
}

#[gpui::test]
fn desktop_update_retries_on_demand_and_retains_a_staged_restart(cx: &mut gpui::TestAppContext) {
    use super::super::updates_ui::AppInstall;
    use bruhs_core::updates::release::StageProgress;
    use bruhs_models::updates::{AppUpdateState, ReleaseUpdate};
    cx.executor().allow_parking();
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let bundle = dir.path().join("Unsigned.app");
    std::fs::create_dir(&bundle).unwrap();
    let updates = workspace.read_with(cx, |workspace, _| workspace.updates.clone());
    let release = |state| {
        let mut report = update_report(("1", "1"), state, vec![]);
        report.app.command = None;
        report.app.release = Some(ReleaseUpdate {
            current_version: "0.1.0".into(),
            latest_version: Some("0.2.0".into()),
            release_url: Some("https://example.invalid/releases".into()),
            download_url: Some("http://127.0.0.1:0/update.zip".into()),
            sha256: Some("0".repeat(64)),
        });
        report
    };
    updates.update(cx, |u, cx| {
        u.bundle = Some(bundle);
        u.set_report_for_test(release(AppUpdateState::UpToDate), cx);
    });
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::About, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-about-check-update");
    assert_no_rendered_bounds(cx, "desktop-update-architecture");
    updates.update(cx, |u, cx| {
        u.translated = true;
        u.set_report_for_test(release(AppUpdateState::Behind), cx)
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-update-architecture");
    click_debug_selector(cx, "desktop-settings-stage-update");
    let failed_at = |cx: &mut gpui::VisualTestContext| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            cx.run_until_parked();
            match updates.read_with(cx, |u, _| u.install.clone()) {
                AppInstall::Failed { at, error, .. } if error.contains("Developer ID") => break at,
                AppInstall::Staging { .. } if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                state => panic!("expected an unsigned-bundle error, got {state:?}"),
            }
        }
    };
    let first = failed_at(cx);
    assert_rendered_bounds(cx, "desktop-settings-update-error");
    click_debug_selector(cx, "desktop-settings-stage-update");
    assert!(failed_at(cx) > first);
    updates.update(cx, |u, cx| {
        u.install = AppInstall::Staging {
            version: "0.2.0".into(),
            progress: StageProgress::Downloading(Some(46)),
        };
        cx.notify();
    });
    cx.run_until_parked();
    updates.update(cx, |u, cx| {
        // An offline refresh can finish while the verified-release download is in flight.
        let mut offline = release(AppUpdateState::Unknown);
        offline.online = false;
        u.set_report_for_test(offline, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-sidebar-update");
    assert_no_rendered_bounds(cx, "desktop-sidebar-check-updates");
    assert_rendered_bounds(cx, "desktop-settings-update-progress");
    assert_no_rendered_bounds(cx, "desktop-settings-stage-update");
    updates.update(cx, |u, cx| {
        u.install = AppInstall::Ready {
            version: "0.2.0".into(),
            staged: dir.path().join("Staged.app"),
            restart_error: None,
        };
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-settings-restart-update");
    click_debug_selector(cx, "desktop-restart-confirm-run");
    updates.read_with(cx, |u, _| assert!(matches!(&u.install, AppInstall::Ready { restart_error: Some(error), .. } if error.contains("Developer ID"))));
    click_debug_selector(cx, "desktop-restart-confirm-later");
    assert_rendered_bounds(cx, "desktop-settings-about-version");
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.modal_focus.restart_row.is_focused(window))
    });
    keys::press(cx, "enter");
    assert_rendered_bounds(cx, "desktop-restart-confirm");
    cx.simulate_keystrokes("escape");
    assert_rendered_bounds(cx, "desktop-settings-about-version");
    assert_rendered_bounds(cx, "desktop-sidebar-update");
}

#[gpui::test]
fn native_task_tabs_keep_content_still_during_keyboard_focus(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let harness = cx.new(|cx| TaskControlGeometryHarness {
            workspace: cx.new(|cx| Workspace::new(window, cx)),
        });
        bruhs_ui::Root::new(harness, window, cx)
    });
    cx.run_until_parked();
    let selectors = ["desktop-task-view-list", "desktop-task-view-board"];
    let before = selectors.map(|selector| cx.debug_bounds(selector).unwrap());
    for (index, selector) in selectors.into_iter().enumerate() {
        cx.simulate_mouse_move(before[index].center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds(selector), Some(before[index]));
    }
    // A click focuses the first item; the arrow keys then move keyboard focus
    // (and the focus ring) across both without resizing either.
    cx.simulate_click(before[0].center(), gpui::Modifiers::default());
    cx.run_until_parked();
    for key in ["right", "left"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        cx.update(|window, _| assert!(window.last_input_was_keyboard()));
        for (index, selector) in selectors.into_iter().enumerate() {
            assert_eq!(
                cx.debug_bounds(selector),
                Some(before[index]),
                "focus resized {selector}"
            );
        }
    }
}

#[gpui::test]
fn saved_snooze_choices_set_the_selected_threads_wake_time(cx: &mut gpui::TestAppContext) {
    use super::super::snooze_options::Choice;
    let (workspace, cx, id, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |this, _, cx| {
        this.snooze_options = Some(vec![Choice::After { minutes: 135 }]);
        assert_eq!(this.snapshot(cx).snooze_options, this.snooze_options);
    });
    open_thread_menu_by_pointer(cx, &id);
    click_debug_selector(cx, "desktop-thread-menu-snooze");
    cx.run_until_parked();
    let choice = rendered_bounds(cx, "desktop-thread-snooze-0");
    let before = EpochMs::now().as_millis();
    cx.simulate_click(choice.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    workspace.update_in(cx, |this, _, _| {
        let until = this
            .threads
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .snoozed_until_ms
            .unwrap();
        assert!(
            (before + 135 * 60_000..=EpochMs::now().as_millis() + 135 * 60_000).contains(&until)
        );
    });
}

#[gpui::test]
fn update_confirm_preserves_the_layout_under_its_scrim(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let updates = workspace.read_with(cx, |workspace, _| workspace.updates.clone());
    updates.update(cx, |updates, cx| {
        updates.set_report_for_test(
            update_report(
                ("0.166.0", "0.167.0"),
                bruhs_models::updates::AppUpdateState::UpToDate,
                vec![],
            ),
            cx,
        );
    });

    for width in [1720., 820.] {
        cx.simulate_resize(gpui::size(px(width), px(850.)));
        cx.run_until_parked();
        assert_eq!(
            workspace.read_with(cx, |workspace, _| workspace.details.inline),
            width == 1720.
        );
        if cx.debug_bounds("thread-details-card").is_none() {
            click_debug_selector(cx, "desktop-thread-details-toggle");
        }
        let details = rendered_bounds(cx, "thread-details-card");
        let composer = rendered_bounds(cx, "desktop-composer");
        click_debug_selector(cx, "desktop-sidebar-update");
        assert_rendered_bounds(cx, "desktop-modal-dialog");
        assert_eq!(rendered_bounds(cx, "thread-details-card"), details);
        assert_eq!(rendered_bounds(cx, "desktop-composer"), composer);
        keys::press(cx, "escape");
        assert_no_rendered_bounds(cx, "desktop-modal-dialog");
        assert_eq!(rendered_bounds(cx, "thread-details-card"), details);
        assert_eq!(rendered_bounds(cx, "desktop-composer"), composer);
    }

    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    let settings = rendered_bounds(cx, "desktop-settings-dialog");
    assert!(workspace.read_with(cx, |workspace, _| workspace
        .blur_scrim
        .clear_bounds()
        .is_some()));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_update(true, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(rendered_bounds(cx, "desktop-settings-dialog"), settings);
    assert!(workspace.read_with(cx, |workspace, _| workspace
        .blur_scrim
        .clear_bounds()
        .is_none()));
}

#[gpui::test]
fn update_confirm_uses_responsive_panel_breakpoints(cx: &mut gpui::TestAppContext) {
    use bruhs_models::updates::AppUpdateState;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let updates = workspace.read_with(cx, |workspace, _| workspace.updates.clone());
    let report = update_report(("0.166.0", "0.167.0"), AppUpdateState::UpToDate, vec![]);
    updates.update(cx, |u, cx| u.set_report_for_test(report, cx));
    workspace.update_in(cx, |ws, _, cx| {
        ws.overlay = Some(Overlay::UpdateConfirm {
            from_settings: true,
            details_open: false,
            expanded_commands: Default::default(),
            toggled: Default::default(),
        });
        cx.notify();
    });

    // At 1040px and 640px: centered 576px dialog, 32px side-by-side footer buttons with 8px gap.
    for width in [1040.0_f32, 640.0_f32] {
        cx.simulate_resize(gpui::size(px(width), px(800.0)));
        cx.run_until_parked();
        let dialog = rendered_bounds(cx, "desktop-modal-dialog");
        let cancel = rendered_bounds(cx, "desktop-update-confirm-cancel");
        let run = rendered_bounds(cx, "desktop-update-confirm-run");
        assert!(
            (f32::from(dialog.size.width) - 576.0).abs() <= 1.0,
            "width={width}: expected 576px dialog, got {:?}",
            dialog.size.width
        );
        assert!(
            (f32::from(cancel.size.height) - theme::CONTROL_PX).abs() <= 1.0
                && (f32::from(run.size.height) - theme::CONTROL_PX).abs() <= 1.0,
            "width={width}: expected 32px buttons, got {:?} and {:?}",
            cancel.size.height,
            run.size.height
        );
        assert!(
            (f32::from(cancel.origin.y) - f32::from(run.origin.y)).abs() <= 1.0,
            "width={width}: expected side-by-side buttons, got y={:?} and {:?}",
            cancel.origin.y,
            run.origin.y
        );
        let gap = f32::from(run.left()) - f32::from(cancel.right());
        assert!(
            (gap - 8.0).abs() <= 1.0,
            "width={width}: expected 8px horizontal gap, got {gap}"
        );
    }

    // The compact dialog stays centered and stacks its actions.
    for (width, height) in [(639.0_f32, 800.0_f32), (540.0, 480.0)] {
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        let dialog = rendered_bounds(cx, "desktop-modal-dialog");
        let cancel = rendered_bounds(cx, "desktop-update-confirm-cancel");
        let run = rendered_bounds(cx, "desktop-update-confirm-run");
        assert!(dialog.left() > px(0.0) && dialog.right() < px(width));
        let center = gpui::point(px(width / 2.0), px(height / 2.0));
        let delta = dialog.center() - center;
        assert!(delta.x.abs() <= px(1.0) && delta.y.abs() <= px(1.0));
        assert!(
            (f32::from(cancel.size.height) - 36.0).abs() <= 1.0
                && (f32::from(run.size.height) - 36.0).abs() <= 1.0,
            "width={width}: expected 36px stacked buttons, got {:?} and {:?}",
            cancel.size.height,
            run.size.height
        );
        let gap = f32::from(run.top()) - f32::from(cancel.bottom());
        assert!(
            (gap - 8.0).abs() <= 1.0,
            "width={width}: expected 8px vertical gap, got {gap}"
        );
    }
}

#[gpui::test]
fn update_confirm_keeps_details_and_actions_reachable_at_high_zoom(cx: &mut gpui::TestAppContext) {
    use bruhs_models::updates::AppUpdateState;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let report = update_report(("0.166.0", "0.167.0"), AppUpdateState::UpToDate, vec![]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.updates
            .update(cx, |updates, cx| updates.set_report_for_test(report, cx));
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::About, cx);
    });

    cx.simulate_resize(gpui::size(gpui::px(640.0), gpui::px(480.0)));
    for zoom in [2.5, 3.0] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.set_zoom(zoom, window, cx);
            ws.activate_sidebar_update(true, window, cx);
        });
        cx.run_until_parked();

        let dialog = rendered_bounds(cx, "desktop-modal-dialog");
        let cancel = rendered_bounds(cx, "desktop-update-confirm-cancel");
        let update = rendered_bounds(cx, "desktop-update-confirm-run");
        let scroll = workspace.read_with(cx, |ws, _| ws.modal_scroll.clone());
        let body = scroll.bounds();
        assert!(dialog.top() >= gpui::px(0.0) && dialog.bottom() <= gpui::px(480.0));
        for target in [cancel, update] {
            assert!(
                target.left() >= dialog.left()
                    && target.right() <= dialog.right()
                    && target.top() >= body.bottom()
                    && target.bottom() <= dialog.bottom(),
                "zoom {zoom}: action {target:?} must fit below the details in {dialog:?}"
            );
        }
        assert!(
            body.size.height >= gpui::px(theme::CONTROL_PX * zoom),
            "zoom {zoom}: update details need room to show at least one control"
        );
        assert!(scroll.max_offset().y > gpui::px(0.0));
        let start = scroll.offset().y;
        keys::press(cx, "pagedown");
        assert!(
            scroll.offset().y < start,
            "Page Down scrolls update details"
        );
        assert_eq!(rendered_bounds(cx, "desktop-update-confirm-run"), update);
        keys::press(cx, "pageup");
        assert_eq!(scroll.offset().y, start);

        keys::press(cx, "tab");
        assert!(workspace.update_in(cx, |ws, window, cx| {
            ws.modal_start_focus_handle.contains_focused(window, cx)
        }));
        keys::press(cx, "escape");
        assert_no_rendered_bounds(cx, "desktop-update-confirm-run");
        assert!(workspace.update_in(cx, |ws, window, _| {
            ws.settings_visible() && ws.modal_focus.update_all.is_focused(window)
        }));
    }
    workspace.update_in(cx, |ws, window, cx| ws.set_zoom(1.0, window, cx));
}
