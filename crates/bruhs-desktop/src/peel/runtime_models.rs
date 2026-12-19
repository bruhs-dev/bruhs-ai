use bruhs_core::agent_extensions::availability::ProviderAvailability;
use bruhs_desktop::acp_models;
use bruhs_models::{agent::AgentProvider, runtime_models::RuntimeModels};
use bruhs_peel::chat::RuntimeModelHost;
use std::{collections::HashSet, io, path::Path};
use tokio::runtime::Handle;

pub(super) struct Host(pub Handle);

impl RuntimeModelHost for Host {
    fn disabled(&self, project: &Path) -> io::Result<HashSet<AgentProvider>> {
        let prefs = ProviderAvailability::load_for_project(project)?;
        Ok(AgentProvider::ALL
            .into_iter()
            .filter(|provider| !prefs.enabled(*provider))
            .collect())
    }

    fn list(&self, provider: AgentProvider, project: &Path) -> RuntimeModels {
        if provider == AgentProvider::Acp {
            return acp(project);
        }
        self.0
            .block_on(bruhs_core::agent::list_runtime_models_for_project(
                provider, project,
            ))
    }
}

fn acp(project: &Path) -> RuntimeModels {
    let prefs = ProviderAvailability::load_for_project(project).ok();
    match acp_models::load() {
        Ok(instances) => RuntimeModels {
            models: instances
                .into_iter()
                .filter(|instance| prefs.as_ref().is_some_and(|p| instance.enabled(p)))
                .flat_map(|instance| instance.choices)
                .collect(),
            error: None,
        },
        Err(error) => RuntimeModels {
            models: Vec::new(),
            error: Some(format!("Could not read ACP agents: {error}")),
        },
    }
}

#[cfg(test)]
#[path = "runtime_models_tests.rs"]
mod tests;
