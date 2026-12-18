use bruhs_models::agent::AgentProvider;
use bruhs_peel::chat::{RuntimeCheck, RuntimeHost, RuntimeState};
use std::{collections::HashSet, io, sync::Mutex};

#[derive(Default)]
pub struct Fixture(Mutex<HashSet<AgentProvider>>);

impl RuntimeHost for Fixture {
    fn disabled(&self) -> io::Result<HashSet<AgentProvider>> {
        Ok(self
            .0
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?
            .clone())
    }

    fn set_enabled(&self, provider: AgentProvider, enabled: bool) -> io::Result<()> {
        let mut disabled = self.0.lock().map_err(|_| io::Error::other("poisoned"))?;
        if enabled {
            disabled.remove(&provider);
        } else {
            disabled.insert(provider);
        }
        drop(disabled);
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        let disabled = self.0.lock().map(|set| set.clone()).unwrap_or_default();
        [
            (
                AgentProvider::Claude,
                RuntimeState::Ready,
                Some("2.1.4"),
                None,
            ),
            (
                AgentProvider::Codex,
                RuntimeState::SignedOut,
                Some("0.98.0"),
                None,
            ),
            (
                AgentProvider::Cursor,
                RuntimeState::NotInstalled,
                None,
                None,
            ),
            (
                AgentProvider::Antigravity,
                RuntimeState::NotInstalled,
                None,
                None,
            ),
            (AgentProvider::Grok, RuntimeState::NotInstalled, None, None),
            (
                AgentProvider::OpenCode,
                RuntimeState::Ready,
                Some("1.2.0"),
                Some(12),
            ),
        ]
        .into_iter()
        .map(|(provider, state, version, models)| RuntimeCheck {
            provider,
            state: if disabled.contains(&provider) {
                RuntimeState::Disabled
            } else {
                state
            },
            version: version.map(str::to_owned),
            models,
        })
        .collect()
    }
}
