use super::{open_browser, Cancel};
use bruhs_models::{
    agent::AgentProvider,
    logic::cli_login::{AuthStatus, CliSetup, CliSetupStep},
};
use bruhs_peel::chat::{
    self, AccountCheck as Checked, AccountOperation as Op, AccountStatus as Status, AccountTarget,
};
use tokio::runtime::Handle;

fn external_step(provider: AgentProvider, status: &AuthStatus, login: bool) -> Checked {
    let Some(setup) = CliSetup::for_provider(provider) else {
        return Status::Disabled.into();
    };
    match CliSetupStep::for_status(setup, status, login) {
        None => Status::Ready.into(),
        Some(step) => Checked {
            status: Status::Needs(step),
            command: status
                .terminal_setup
                .clone()
                .filter(|_| step == CliSetupStep::TerminalSetup),
            error: status.error.clone(),
        },
    }
}

async fn check_account(target: AccountTarget, operation: Op) -> Checked {
    use bruhs_core::agent_extensions::availability::ProviderAvailability;
    use bruhs_desktop::auth::{self, DesktopAuthStatus, LoginTiming};

    let AccountTarget {
        provider,
        model,
        project,
    } = target;
    let enabled = match ProviderAvailability::load_for_project(&project) {
        Ok(state) => state.enabled(provider),
        Err(_) => return Status::Needs(CliSetupStep::CheckFailed).into(),
    };
    if !enabled {
        return Status::Disabled.into();
    }
    if operation == Op::InstallGuide {
        let Some(setup) = CliSetup::for_provider(provider) else {
            return Status::Disabled.into();
        };
        return if open_browser(setup.install_guide).await {
            Status::Needs(CliSetupStep::Install)
        } else {
            Status::GuideFailed
        }
        .into();
    }
    if provider.is_external() {
        let status =
            bruhs_core::agent::health::external_setup_status(provider, Some(&model), &project)
                .await;
        return external_step(provider, &status, operation == Op::Login);
    }
    let status = match (provider, operation) {
        (AgentProvider::Codex, Op::Login) => {
            auth::run_codex_login_with("codex", LoginTiming::default()).await
        }
        (AgentProvider::Codex, _) => auth::fetch_codex_status_with("codex").await,
        (_, Op::Login) => auth::run_claude_login_and_fetch_status().await,
        _ => auth::fetch_auth_status_with(auth::CLAUDE_PROGRAM).await,
    };
    match status {
        DesktopAuthStatus::SignedIn(_) => Status::Ready.into(),
        DesktopAuthStatus::SignedOut(info) => Checked {
            status: Status::Needs(info.step()),
            command: None,
            error: info.error,
        },
    }
}

pub(super) struct Setup;

impl chat::SetupHost for Setup {
    fn terminal_command(&self, provider: AgentProvider, sign_in: bool) -> Option<String> {
        bruhs_core::agent::health::setup_terminal_command(provider, sign_in)
    }
}

pub(super) fn account(runtime: Handle) -> chat::Account {
    use bruhs_models::logic::cli_login::CHECK_MIN_VISIBLE_MS;

    chat::Account::new(move |target, operation| {
        let runtime = runtime.clone();
        async move {
            let task = runtime.spawn(async move {
                let check = check_account(target, operation);
                if operation == Op::Recheck {
                    let delay =
                        tokio::time::sleep(std::time::Duration::from_millis(CHECK_MIN_VISIBLE_MS));
                    tokio::join!(check, delay).0
                } else {
                    check.await
                }
            });
            let _cancel = Cancel(task.abort_handle());
            task.await
                .unwrap_or_else(|_| Status::Needs(CliSetupStep::CheckFailed).into())
        }
    })
}

#[cfg(all(test, unix))]
#[path = "account/tests.rs"]
mod tests;
