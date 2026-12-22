use super::automations::owner;
use bruhs_core::import::agents::{self, AgentRoots};
use bruhs_models::{
    imports::AgentScan,
    logic::portable::ImportSource,
    reactive::{ReactiveChange, ReactiveCommand, ReactiveSnapshot},
};
use bruhs_peel::MoveInHost;
use std::path::Path;

pub(super) struct Host {
    roots: AgentRoots,
    runtime: tokio::runtime::Handle,
}

impl Host {
    pub(super) fn new(runtime: tokio::runtime::Handle) -> Self {
        Self {
            roots: AgentRoots::from_env(),
            runtime,
        }
    }
}

impl MoveInHost for Host {
    fn scan(&self, source: ImportSource, folder: Option<&str>) -> Result<AgentScan, String> {
        agents::scan(&self.roots, source, folder.map(Path::new)).map_err(|e| e.to_string())
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        self.runtime
            .block_on(owner()?.reactive_snapshot())
            .map_err(|_| "Couldn’t load the crew. Check the background service and refresh.".into())
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        match &command {
            ReactiveCommand::CreateBruh {
                agent,
                access,
                effort: None,
                ..
            } if agent.memory.is_empty()
                && agent.project_path.is_empty()
                && agent.model == bruhs_models::agent::DEFAULT_AGENT_MODEL
                && agent.enabled
                && *access == Default::default()
                && bruhs_models::Uuid::parse_str(&agent.id).is_ok() => {}
            ReactiveCommand::Propose {
                change: ReactiveChange::SetMemory { agent_id, memory },
            } if bruhs_models::ids::validate_id(agent_id).is_ok() && !memory.trim().is_empty() => {}
            _ => return Err("Unsupported Move in change.".into()),
        }
        self.runtime
            .block_on(owner()?.reactive_command(&command))
            .map_err(|_| "Couldn’t confirm the change. Check the crew before trying again.".into())
    }
}

#[cfg(test)]
#[path = "move_in/tests.rs"]
mod tests;
