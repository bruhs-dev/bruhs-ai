use super::*;

#[test]
fn cli_setup_distinguishes_install_sign_in_and_failed_checks() {
    let codex = CliSetup::for_provider(AgentProvider::Codex).unwrap();
    let legacy = AuthStatus::unknown("Codex CLI not found. Install it first.");
    let step = CliSetupStep::after_check(
        legacy.cli_missing_for(codex.provider),
        legacy.error.as_deref(),
        true,
    );
    assert_eq!(step, CliSetupStep::Install);
    assert_eq!(
        step.command(codex).as_deref(),
        Some("npm install -g @openai/codex")
    );
    assert_eq!(
        CliSetupStep::after_check(false, None, false),
        CliSetupStep::SignIn
    );
    assert_eq!(
        CliSetupStep::after_check(false, Some("timed out"), true),
        CliSetupStep::CheckFailed
    );
    assert_eq!(
        CliSetupStep::SignInIncomplete.command(codex).as_deref(),
        Some("codex login")
    );
    assert!(CliSetup::for_provider(AgentProvider::Claude).is_some());
    for provider in AgentProvider::ALL {
        let setup = CliSetup::for_provider(provider).unwrap();
        assert_eq!(
            CliSetupStep::Install.command(setup).is_some(),
            provider != AgentProvider::Acp
        );
    }
}

#[test]
fn install_step_has_no_path_advice_and_checks_report_back() {
    let codex = CliSetup::for_provider(AgentProvider::Codex).unwrap();
    assert_eq!(
        CliSetupStep::Install.detail(codex, "on this computer"),
        None
    );
    assert!(CliSetupStep::SignIn
        .detail(codex, "on this computer")
        .is_some());
    assert_eq!(
        CliSetupStep::Install.note(SetupNote::Unchanged),
        "Checked again: still not installed."
    );
    assert_eq!(
        CliSetupStep::SignIn.note(SetupNote::Unchanged),
        "Checked again: still signed out."
    );
    assert_eq!(
        CliSetupStep::Install.note(SetupNote::Watching),
        "Watching for the install to finish…"
    );
}

#[test]
fn external_setup_distinguishes_readiness_sign_in_and_registration() {
    for provider in [
        AgentProvider::Cursor,
        AgentProvider::Antigravity,
        AgentProvider::Grok,
        AgentProvider::OpenCode,
    ] {
        let setup = CliSetup::for_provider(provider).unwrap();
        let signed_out = AuthStatus {
            terminal_setup: CliSetupStep::TerminalSetup.command(setup),
            ..AuthStatus::default()
        };
        assert_eq!(
            CliSetupStep::for_status(setup, &signed_out, false),
            Some(CliSetupStep::TerminalSetup)
        );
        let ready = AuthStatus {
            setup_complete: true,
            ..AuthStatus::default()
        };
        assert_eq!(CliSetupStep::for_status(setup, &ready, false), None);
    }
    let acp = CliSetup::for_provider(AgentProvider::Acp).unwrap();
    let unconfigured = AuthStatus {
        configuration_required: true,
        ..AuthStatus::default()
    };
    assert_eq!(
        CliSetupStep::for_status(acp, &unconfigured, false),
        Some(CliSetupStep::ConfigureAcp)
    );
    assert_eq!(CliSetupStep::TerminalSetup.command(acp), None);
    let alt = SwitchAlternative::new(
        AgentProvider::Claude.default_model().unwrap(),
        AgentProvider::Claude.label(),
    );
    assert_eq!(alt.button_label(), "Use Claude Code");
}

#[test]
fn setup_displays_the_installer_from_the_provider_host() {
    let setup = CliSetup::for_provider(AgentProvider::Antigravity).unwrap();
    let status: AuthStatus = serde_json::from_value(serde_json::json!({
        "cli_missing": true,
        "install_command": "host installer"
    }))
    .unwrap();
    let step = CliSetupStep::for_status(setup, &status, false).unwrap();
    assert_eq!(step, CliSetupStep::Install);
    assert_eq!(
        step.command_for_status(setup, &status).as_deref(),
        Some("host installer")
    );
}

#[test]
fn cursor_and_antigravity_have_prefillable_installers() {
    for (provider, unix_url, windows_url) in [
        (
            AgentProvider::Cursor,
            "https://cursor.com/install",
            "https://cursor.com/install?win32=true",
        ),
        (
            AgentProvider::Antigravity,
            "https://antigravity.google/cli/install.sh",
            "https://antigravity.google/cli/install.ps1",
        ),
    ] {
        assert_eq!(
            install_command(provider, false).unwrap(),
            format!("curl -fsSL {unix_url} | bash")
        );
        assert_eq!(
            install_command(provider, true).unwrap(),
            format!(r#"powershell.exe -NoProfile -Command "irm '{windows_url}' | iex""#)
        );
    }
}

#[test]
fn codex_login_status_reads_the_cli() {
    assert_eq!(
        codex_login_status(true, "Logged in using ChatGPT\n", ""),
        CliLogin::SignedIn {
            method: Some("ChatGPT".into())
        }
    );
    assert_eq!(
        codex_login_status(true, "Logged in using an API key\n", ""),
        CliLogin::SignedIn {
            method: Some("an API key".into())
        }
    );
    assert_eq!(
        codex_login_status(false, "Not logged in\n", ""),
        CliLogin::SignedOut
    );
    assert_eq!(
        codex_login_status(true, "Not logged in. Run `codex login`.\n", ""),
        CliLogin::SignedOut
    );
    assert_eq!(
        codex_login_status(false, "", "panic: boom"),
        CliLogin::Unknown("Codex reported: panic: boom".into())
    );
    assert_eq!(
        codex_login_status(true, "", ""),
        CliLogin::Unknown("Codex printed no login status".into())
    );
}
