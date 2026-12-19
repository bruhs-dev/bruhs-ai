use super::*;
use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

const CHILD: &str = "BRUHS_PEEL_ACCOUNT_CHILD";

const CURSOR: &str = r#"#!/bin/sh
case "$1" in
    --version) echo "2026.12.01"; exit 0 ;;
    status)
        if [ -f "$HOME/cursor-signed-in" ]; then echo "Logged in as fixture@example.test"; else echo "Not logged in"; fi
        exit 0 ;;
esac
exit 1
"#;

fn in_isolated_home(full_name: &str, check: impl FnOnce(&Path)) {
    if env::var_os(CHILD).is_none() {
        let (_, name) = full_name.split_once("::").expect("a test path");
        let dir = bruhs_os::temp::tempdir().expect("isolated home");
        let root = dir.path().canonicalize().expect("canonical home");
        fs::create_dir(root.join("bin")).expect("isolated executables");
        fs::create_dir(root.join("project")).expect("fixture project");
        let output = Command::new(env::current_exe().expect("test executable"))
            .args(["--exact", name, "--nocapture"])
            .current_dir(&root)
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", &root)
            .env(
                "PATH",
                env::join_paths([
                    root.join("bin").as_path(),
                    Path::new("/usr/bin"),
                    Path::new("/bin"),
                ])
                .expect("isolated search path"),
            )
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .output()
            .expect("launch isolated test");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed; 0 failed"),
            "{stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    check(&env::current_dir().expect("isolated home"));
}

fn run(target: &AccountTarget, operation: Op) -> Checked {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(check_account(target.clone(), operation))
}

#[test]
fn external_steps_follow_the_gpui_setup_banner() {
    let ready = AuthStatus {
        setup_complete: true,
        ..AuthStatus::default()
    };
    assert_eq!(
        external_step(AgentProvider::Grok, &ready, false),
        Status::Ready.into()
    );
    let missing = AuthStatus {
        cli_missing: true,
        install_command: Some("npm install -g @xai-official/grok".into()),
        ..AuthStatus::default()
    };
    assert_eq!(
        external_step(AgentProvider::Grok, &missing, false).status,
        Status::Needs(CliSetupStep::Install)
    );
    let terminal = AuthStatus {
        terminal_setup: Some(r#""$HOME/.local/bin/agy""#.into()),
        ..AuthStatus::default()
    };
    assert_eq!(
        external_step(AgentProvider::Antigravity, &terminal, false),
        Checked {
            status: Status::Needs(CliSetupStep::TerminalSetup),
            command: Some(r#""$HOME/.local/bin/agy""#.into()),
            error: None,
        }
    );
    let configure = AuthStatus {
        configuration_required: true,
        terminal_setup: Some("unused".into()),
        ..AuthStatus::default()
    };
    assert_eq!(
        external_step(AgentProvider::Acp, &configure, false),
        Status::Needs(CliSetupStep::ConfigureAcp).into()
    );
    let failed = AuthStatus::unknown("timed out");
    assert_eq!(
        external_step(AgentProvider::OpenCode, &failed, false),
        Checked {
            status: Status::Needs(CliSetupStep::CheckFailed),
            command: None,
            error: Some("timed out".into()),
        },
        "the banner shows why the check failed"
    );
    assert_eq!(
        external_step(AgentProvider::OpenCode, &AuthStatus::default(), true),
        Status::Needs(CliSetupStep::SignInIncomplete).into()
    );
}

#[test]
fn cursor_setup_is_checked_with_its_own_cli_and_folder() {
    in_isolated_home(
        concat!(
            module_path!(),
            "::cursor_setup_is_checked_with_its_own_cli_and_folder"
        ),
        |home| {
            let target = AccountTarget {
                provider: AgentProvider::Cursor,
                model: "cursor/auto".into(),
                project: home.join("project"),
            };
            assert_eq!(
                run(&target, Op::Initial).status,
                Status::Needs(CliSetupStep::Install),
                "no cursor-agent on PATH"
            );
            let cli = home.join("bin/cursor-agent");
            fs::write(&cli, CURSOR).expect("fake cursor-agent");
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).expect("executable");
            let checked = run(&target, Op::Recheck);
            assert_eq!(
                (checked.status, checked.command),
                (
                    Status::Needs(CliSetupStep::TerminalSetup),
                    Some("cursor-agent login".into()),
                )
            );
            fs::write(home.join("cursor-signed-in"), "").expect("sign in");
            assert_eq!(run(&target, Op::Recheck), Status::Ready.into());
            bruhs_core::agent_extensions::availability::ProviderAvailability::set_enabled(
                AgentProvider::Cursor,
                false,
            )
            .expect("disable Cursor");
            assert_eq!(run(&target, Op::Recheck), Status::Disabled.into());
        },
    );
}

#[test]
fn setup_terminals_use_the_desktops_install_and_sign_in_commands() {
    use bruhs_peel::chat::SetupHost;
    in_isolated_home(
        concat!(
            module_path!(),
            "::setup_terminals_use_the_desktops_install_and_sign_in_commands"
        ),
        |_| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let setup = Setup(runtime.handle().clone());
            for provider in [
                AgentProvider::Grok,
                AgentProvider::OpenCode,
                AgentProvider::Codex,
            ] {
                assert_eq!(
                    setup.terminal_command(provider, false),
                    bruhs_core::agent::health::setup_terminal_command(provider, false),
                );
            }
            assert_eq!(
                setup
                    .terminal_command(AgentProvider::Grok, false)
                    .as_deref(),
                Some("npm install -g @xai-official/grok")
            );
            assert_eq!(
                setup
                    .terminal_command(AgentProvider::Cursor, true)
                    .as_deref(),
                Some("cursor-agent login"),
                "no Cursor CLI in the default install folder"
            );
        },
    );
}

#[test]
fn ready_acp_agents_offer_each_enabled_instances_first_model() {
    use bruhs_core::agent::health::{ProviderHealth, Status as Health};
    let agent = |id: &str, name: &str, status| {
        let mut row = ProviderHealth::new(AgentProvider::Acp, status);
        row.id = format!("acp/{id}");
        row.name = name.into();
        row
    };
    let health = [
        ProviderHealth::new(AgentProvider::Cursor, Health::Ready),
        agent("team", "Team", Health::Ready),
        agent("down", "Down", Health::Failed),
        agent("off", "Off", Health::Ready),
    ];
    let offered = ready_agents(&health, |id| {
        (id != "off").then(|| format!("acp/{id}/default"))
    });
    assert_eq!(
        offered,
        [SwitchAlternative::new("acp/team/default", "Team")]
    );
}
