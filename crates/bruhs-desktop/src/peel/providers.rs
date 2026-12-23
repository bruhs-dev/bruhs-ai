use bruhs_core::agent::health::{self, ProviderHealth, Status};
use bruhs_core::agent_extensions::availability::ProviderAvailability;
use bruhs_desktop::auth::{self, DesktopAuthStatus};
use bruhs_models::agent::AgentProvider;
use bruhs_models::agent_extensions::AcpInstance;
use bruhs_peel::chat::{CustomRuntime, RuntimeCheck, RuntimeHost, RuntimeInventory, RuntimeState};
use std::{collections::HashSet, io, path::Path};
use tokio::runtime::Handle;

#[cfg(target_os = "macos")]
#[path = "providers/registry.rs"]
mod registry;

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
    #[cfg(target_os = "macos")]
    fn offers_registry(&self) -> bool {
        true
    }
    #[cfg(target_os = "macos")]
    fn registry(&self, refresh: bool) -> io::Result<bruhs_peel::chat::RegistryCatalog> {
        registry::catalog(&self.0, refresh)
    }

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
        self.inventory().builtin
    }

    fn edit_instance(
        &self,
        before: Option<&AcpInstance>,
        after: Option<&AcpInstance>,
    ) -> io::Result<()> {
        bruhs_core::agent_extensions::instances::edit(before, after)
    }

    fn supports_device_values(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn edit_instance_with_values(
        &self,
        before: Option<&AcpInstance>,
        after: Option<&AcpInstance>,
        values: std::collections::BTreeMap<bruhs_models::Uuid, peel::SecretText>,
    ) -> io::Result<()> {
        if values.is_empty() {
            return self.edit_instance(before, after);
        }
        if !self.supports_device_values() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        bruhs_core::agent_extensions::instances::edit_with_values(
            before,
            after,
            values
                .into_iter()
                .map(|(id, value)| (id, value.into_unprotected().into()))
                .collect(),
        )
    }

    fn inventory(&self) -> RuntimeInventory {
        let Ok(prefs) = ProviderAvailability::load() else {
            return RuntimeInventory::default();
        };
        let rows = self.0.block_on(checks(prefs));
        let custom = cfg!(target_os = "macos").then(|| {
            let config = bruhs_core::agent_extensions::load_config().map_err(|_| {
                "Could not read custom providers. Check the configuration and refresh."
            })?;
            Ok(config
                .acp
                .into_iter()
                .map(|instance| {
                    let status = rows
                        .iter()
                        .find(|row| {
                            row.provider == AgentProvider::Acp
                                && row.id.strip_prefix("acp/") == Some(instance.id.as_str())
                                && row.environment_enabled == instance.enabled
                        })
                        .map(state);
                    CustomRuntime { instance, status }
                })
                .collect())
        });
        let builtin = rows
            .iter()
            .filter(|row| row.provider != AgentProvider::Acp)
            .map(|row| RuntimeCheck {
                provider: row.provider,
                state: state(row),
                version: row.version.clone(),
                models: row.model_count,
            })
            .collect();
        RuntimeInventory { builtin, custom }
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
        #[cfg(target_os = "macos")]
        {
            let mut initial = AcpInstance::kiro(
                "test-agent".into(),
                "Fixture agent".into(),
                "/fixtures/not-installed",
            );
            initial.enabled = false;
            reopened.edit_instance(None, Some(&initial)).unwrap();
            let custom = reopened.inventory().custom.unwrap().unwrap();
            assert_eq!(custom.len(), 1);
            assert_eq!(custom[0].instance, initial);
            assert_eq!(custom[0].status, Some(RuntimeState::Disabled));
            let mut newer = initial.clone();
            newer.name = "New name".into();
            reopened
                .edit_instance(Some(&initial), Some(&newer))
                .unwrap();
            assert!(reopened.edit_instance(Some(&initial), None).is_err());
            reopened.edit_instance(Some(&newer), None).unwrap();
            assert!(bruhs_core::agent_extensions::load_config()
                .unwrap()
                .acp
                .is_empty());
        }
    }
}
