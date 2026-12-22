use super::server_client::ServerClient;
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use bruhs_peel::AutomationHost;
use std::path::Path;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

impl AutomationHost for Host {
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        self.0
            .block_on(ServerClient::workbench_client().reactive_snapshot())
            .map_err(|_| {
                "Couldn’t load schedules. Check the background service and refresh.".into()
            })
    }

    fn trusted(&self, project: &str) -> bool {
        bruhs_core::workspace_trust::is_trusted(Path::new(project))
    }

    fn runs(&self, agent: &str) -> Result<Vec<ReactiveRun>, String> {
        bruhs_models::ids::validate_id(agent).map_err(|_| "Invalid agent ID.")?;
        self.0
            .block_on(ServerClient::workbench_client().agent_runs(agent, None))
            .map_err(|_| "Couldn’t load run history. Showing recent records only.".into())
    }

    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        self.0
            .block_on(ServerClient::workbench_client().task_models(project))
            .map_err(|_| "Couldn’t load models for this project.".into())
    }

    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        if !matches!(
            command,
            ReactiveCommand::SaveScheduledTask {
                signing_secret: None,
                destination: None,
                ..
            } | ReactiveCommand::SetAutomationEnabled { .. }
        ) {
            return Err("Unsupported automation change.".into());
        }
        self.0
            .block_on(ServerClient::workbench_client().reactive_command(&command))
            .map_err(|_| "Couldn’t confirm the change. Refresh before trying again.".into())
    }
}
