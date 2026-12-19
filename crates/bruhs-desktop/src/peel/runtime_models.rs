use bruhs_core::agent_extensions::availability::ProviderAvailability;
use bruhs_core::agent_extensions::kiro::Catalog;
use bruhs_desktop::acp_models;
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{AcpDriver, KiroAgents},
    runtime_models::RuntimeModels,
};
use bruhs_peel::chat::RuntimeModelHost;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
};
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

    fn kiro_agents(&self, instance: &str) -> Option<KiroAgents> {
        let instance = bruhs_core::agent_extensions::load_config()
            .ok()?
            .acp
            .into_iter()
            .find(|a| a.id == instance && a.driver == Some(AcpDriver::Kiro))?;
        Some(Catalog::load(&instance).agents)
    }

    fn accents(&self) -> HashMap<String, u32> {
        acp_models::load()
            .map(|instances| {
                instances
                    .into_iter()
                    .filter_map(|instance| Some((instance.id, instance.accent?)))
                    .collect()
            })
            .unwrap_or_default()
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
