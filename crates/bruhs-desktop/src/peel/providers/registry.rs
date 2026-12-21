use bruhs_core::agent_extensions::{self, registry};
use bruhs_peel::chat::{RegistryAgent, RegistryCatalog};
use std::{
    collections::HashSet,
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tokio::runtime::Handle;

struct Release {
    agent: registry::Agent,
    runtime: Handle,
}

fn configured() -> io::Result<HashSet<String>> {
    Ok(agent_extensions::load_config()?
        .acp
        .into_iter()
        .filter_map(|agent| agent.registry.map(|r| r.agent_id))
        .collect())
}

pub(super) fn catalog(runtime: &Handle, refresh: bool) -> io::Result<RegistryCatalog> {
    let added = configured()?;
    let catalog = runtime.block_on(registry::catalog(refresh))?;
    Ok(RegistryCatalog {
        cached: catalog.cached,
        added,
        agents: catalog
            .agents
            .into_iter()
            .map(|agent| {
                Arc::new(Release {
                    agent,
                    runtime: runtime.clone(),
                }) as Arc<dyn RegistryAgent>
            })
            .collect(),
    })
}

impl RegistryAgent for Release {
    fn name(&self) -> &str {
        &self.agent.name
    }
    fn description(&self) -> &str {
        &self.agent.description
    }
    fn origin(&self) -> bruhs_models::agent_extensions::RegistryOrigin {
        self.agent.origin()
    }
    fn search_rank(&self, q: &str) -> Option<u8> {
        self.agent.search_rank(q)
    }
    fn prepare(&self, stop: &AtomicBool) -> io::Result<String> {
        if stop.load(Ordering::Acquire) || configured()?.contains(&self.agent.id) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.runtime.block_on(async {
            let stopped = async {
                while !stop.load(Ordering::Acquire) {
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                }
            };
            let prepared = tokio::select! {
                biased;
                () = stopped => return Err(io::ErrorKind::Interrupted.into()),
                result = registry::prepare(&self.agent) => result?,
            };
            prepared
                .command
                .into_os_string()
                .into_string()
                .map_err(|_| io::ErrorKind::InvalidData.into())
        })
    }
}
