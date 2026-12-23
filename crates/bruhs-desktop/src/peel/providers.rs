use bruhs_core::agent::health::{self, ProviderHealth, Status};
use bruhs_core::agent_extensions::availability::ProviderAvailability;
use bruhs_desktop::auth::{self, DesktopAuthStatus};
use bruhs_models::agent::AgentProvider;
use bruhs_peel::chat::{RuntimeCheck, RuntimeHost, RuntimeState};
use std::{collections::HashSet, io, path::Path};
use tokio::runtime::Handle;

const BUILT_IN: [AgentProvider; 6] = [
    AgentProvider::Claude,
    AgentProvider::Codex,
    AgentProvider::Cursor,
    AgentProvider::Antigravity,
    AgentProvider::Grok,
    AgentProvider::OpenCode,
];

pub(super) struct Host(pub Handle);

impl RuntimeHost for Host {
    fn offers_setup(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn open_guide(&self, provider: AgentProvider) -> bool {
        bruhs_models::logic::cli_login::CliSetup::for_provider(provider)
            .is_some_and(|setup| self.0.block_on(super::open_browser(setup.install_guide)))
    }

    fn setup_command(&self, provider: AgentProvider, login: bool) -> Option<String> {
        health::setup_terminal_command(provider, login)
    }

    fn sign_in(&self, provider: AgentProvider) -> bool {
        self.0.block_on(async move {
            let result = match provider {
                AgentProvider::Codex => {
                    auth::run_codex_login_with("codex", auth::LoginTiming::default()).await
                }
                AgentProvider::Claude => auth::run_claude_login_and_fetch_status().await,
                _ => return false,
            };
            matches!(result, DesktopAuthStatus::SignedIn(_))
        })
    }

    fn disabled(&self) -> io::Result<HashSet<AgentProvider>> {
        let prefs = ProviderAvailability::load()?;
        Ok(BUILT_IN
            .into_iter()
            .filter(|provider| !prefs.environment_enabled(*provider))
            .collect())
    }

    fn set_enabled(&self, provider: AgentProvider, enabled: bool) -> io::Result<()> {
        ProviderAvailability::set_enabled(provider, enabled)
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        let Ok(prefs) = ProviderAvailability::load() else {
            return Vec::new();
        };
        self.0
            .block_on(checks(prefs))
            .iter()
            .filter(|row| row.provider != AgentProvider::Acp)
            .map(|row| RuntimeCheck {
                provider: row.provider,
                state: state(row),
                version: row.version.clone(),
                models: row.model_count,
            })
            .collect()
    }
}

fn state(row: &ProviderHealth) -> RuntimeState {
    if row.is_ready() {
        return RuntimeState::Ready;
    }
    match row.status {
        Status::Ready | Status::Configured | Status::SignedIn => RuntimeState::NeedsSetup,
        Status::SignedOut => RuntimeState::SignedOut,
        Status::Installed => RuntimeState::Installed,
        Status::NotInstalled => RuntimeState::NotInstalled,
        Status::Disabled => RuntimeState::Disabled,
        Status::TimedOut => RuntimeState::TimedOut,
        Status::Failed => RuntimeState::Failed,
    }
}

async fn native(provider: AgentProvider, enabled: bool) -> ProviderHealth {
    if !enabled {
        return ProviderHealth::new(provider, Status::Disabled);
    }
    let program = if provider == AgentProvider::Claude {
        auth::CLAUDE_PROGRAM
    } else {
        "codex"
    };
    let mut row = ProviderHealth::new(provider, Status::Failed);
    let (version, signed) = tokio::join!(health::native_cli_version(Path::new(program)), async {
        if provider == AgentProvider::Claude {
            auth::fetch_auth_status_with(program).await
        } else {
            auth::fetch_codex_status_with(program).await
        }
    });
    row.status = match signed {
        DesktopAuthStatus::SignedIn(_) => Status::SignedIn,
        DesktopAuthStatus::SignedOut(account) if account.error.is_none() => Status::SignedOut,
        DesktopAuthStatus::SignedOut(_) => {
            version.as_ref().err().copied().unwrap_or(Status::Failed)
        }
    };
    row.version = version.ok().flatten();
    row
}

async fn checks(prefs: ProviderAvailability) -> Vec<ProviderHealth> {
    let (claude, codex, external) = tokio::join!(
        native(AgentProvider::Claude, prefs.enabled(AgentProvider::Claude)),
        native(AgentProvider::Codex, prefs.enabled(AgentProvider::Codex)),
        health::external_provider_health(&prefs),
    );
    let mut rows = vec![claude, codex];
    rows.extend(external);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peel_runtime_switches_round_trip_through_the_shared_markers() {
        if std::env::var_os("BRUHS_PEEL_RUNTIME_CHILD").is_none() {
            let root = bruhs_os::temp::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "providers::tests::peel_runtime_switches_round_trip_through_the_shared_markers",
                ])
                .env("BRUHS_PEEL_RUNTIME_CHILD", "1")
                .env("BRUHS_WORKBENCH_DIR", root.path())
                .env("HOME", root.path())
                .env("PATH", root.path().join("bin"))
                .status()
                .unwrap();
            assert!(status.success());
            assert!(root.path().join("disabled-providers").is_dir());
            return;
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let host = Host(runtime.handle().clone());
        assert!(host.disabled().unwrap().is_empty());
        host.set_enabled(AgentProvider::Grok, false).unwrap();
        host.set_enabled(AgentProvider::Codex, false).unwrap();
        let reopened = Host(runtime.handle().clone());
        assert_eq!(
            reopened.disabled().unwrap(),
            HashSet::from([AgentProvider::Grok, AgentProvider::Codex])
        );
        let refused =
            bruhs_core::agent_extensions::availability::require_enabled(AgentProvider::Codex)
                .unwrap_err();
        assert!(refused.contains("Codex is disabled"), "{refused}");
        let checks = reopened.check();
        let found = |provider| {
            checks
                .iter()
                .find(|row| row.provider == provider)
                .map(|row| row.state)
        };
        assert_eq!(found(AgentProvider::Grok), Some(RuntimeState::Disabled));
        assert_eq!(found(AgentProvider::Codex), Some(RuntimeState::Disabled));
        assert!(found(AgentProvider::Claude).is_some_and(|state| state != RuntimeState::Ready));
        reopened.set_enabled(AgentProvider::Codex, true).unwrap();
        assert_eq!(
            Host(runtime.handle().clone()).disabled().unwrap(),
            HashSet::from([AgentProvider::Grok])
        );
        assert!(
            bruhs_core::agent_extensions::availability::require_enabled(AgentProvider::Codex)
                .is_ok()
        );
    }
}
