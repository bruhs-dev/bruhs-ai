use super::server_client::ServerClient;
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use bruhs_peel::AutomationHost;
use std::path::Path;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

pub(super) fn owner() -> Result<ServerClient, String> {
    let client = ServerClient::workbench_client();
    client
        .workbench_app_url()
        .ok_or("A local owner service is required.")?;
    Ok(client)
}

fn private_work(db: &Path, id: &str, project: &Path) -> bool {
    if bruhs_models::ids::validate_id(id).is_err() {
        return false;
    }
    let Ok(file) = db.canonicalize() else {
        return false;
    };
    let Some(home) = file.parent() else {
        return false;
    };
    let tree = home.join("bruhs").join(id);
    let work = tree.join("work");
    let marker = tree.join(".bruhs-owned");
    project == work
        && work
            .canonicalize()
            .is_ok_and(|actual| actual == work && actual.is_dir())
        && marker
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() <= 1024)
        && std::fs::read(marker).is_ok_and(|value| value == id.as_bytes())
}

#[cfg(test)]
#[path = "automations/tests.rs"]
mod tests;

#[cfg(target_os = "macos")]
async fn notification_preferences(
    client: &ServerClient,
    edit: Option<bruhs_models::reactive::NotificationSettings>,
) -> Result<bruhs_models::reactive::NotificationSettings, String> {
    let snapshot = match edit {
        None => client.reactive_snapshot().await,
        Some(settings) => {
            client
                .reactive_command(&ReactiveCommand::SetNotificationSettings { settings })
                .await
        }
    }
    .map_err(|_| "Could not access notification preferences.")?;
    Ok(snapshot.notification_settings)
}
#[cfg(target_os = "macos")]
#[path = "automations/screen.rs"]
mod screen;
#[cfg(target_os = "macos")]
fn crew_owner(client: ServerClient) -> Result<ServerClient, String> {
    let unavailable = "A local owner service is required.";
    client
        .local_owner_client()
        .ok()
        .filter(|client| client.owner_token().is_some())
        .ok_or_else(|| unavailable.to_owned())
}

#[cfg(target_os = "macos")]
async fn set_vault(
    client: &ServerClient,
    id: &str,
    entries: Vec<String>,
) -> Result<ReactiveSnapshot, String> {
    let command = ReactiveCommand::SetVault {
        agent_id: id.to_owned(),
        entries,
    };
    client
        .reactive_command(&command)
        .await
        .map_err(|_| "Couldn’t verify Vault access. Refresh before trying again.".into())
}

#[cfg(target_os = "macos")]
async fn plugin_accounts(
    client: &ServerClient,
    change: Option<(&str, &bruhs_models::crew::AppGrant, bool)>,
) -> Result<bruhs_models::apps::AppsListing, String> {
    if let Some((id, grant, on)) = change {
        client
            .set_app_grant(id, grant, on)
            .await
            .map_err(|_| "Couldn’t confirm plugin access.")?;
    }
    client
        .apps_listing()
        .await
        .map_err(|_| "Couldn’t load plugin accounts.".into())
}
impl AutomationHost for Host {
    #[cfg(target_os = "macos")]
    fn crew_plugins(
        &self,
        change: Option<(&str, &bruhs_models::crew::AppGrant, bool)>,
    ) -> Result<bruhs_models::apps::AppsListing, String> {
        self.0
            .block_on(plugin_accounts(&crew_owner(owner()?)?, change))
    }
    #[cfg(target_os = "macos")]
    fn crew_vault(&self) -> Result<bruhs_models::vault::VaultListing, String> {
        self.0
            .block_on(crew_owner(owner()?)?.vault_listing())
            .map_err(|_| "Couldn’t load the Vault.".into())
    }
    #[cfg(target_os = "macos")]
    fn set_crew_vault(&self, id: &str, entries: Vec<String>) -> Result<ReactiveSnapshot, String> {
        self.0
            .block_on(set_vault(&crew_owner(owner()?)?, id, entries))
    }
    #[cfg(target_os = "macos")]
    fn feed_connector(&self) -> Option<bruhs_peel::FeedConnector> {
        Some(screen::connector(self.0.clone()))
    }
    #[cfg(target_os = "macos")]
    fn computer(
        &self,
        id: &str,
        request: Option<bruhs_models::local_tools::ComputerRequest>,
    ) -> Result<bruhs_models::local_tools::ComputerState, String> {
        let client = crew_owner(owner()?)?;
        match request {
            None => self.0.block_on(client.computer_state(id)),
            Some(request) => self.0.block_on(client.computer_request(id, &request)),
        }
        .map_err(|_| "Couldn’t confirm the browser state. Refresh before trying again.".into())
    }
    #[cfg(target_os = "macos")]
    fn notification_zone(&self) -> String {
        bruhs_core::reactive::clock::local_zone_name()
    }
    #[cfg(target_os = "macos")]
    fn notification_preferences(
        &self,
        edit: Option<bruhs_models::reactive::NotificationSettings>,
    ) -> Result<bruhs_models::reactive::NotificationSettings, String> {
        let client = crew_owner(owner()?)?;
        self.0.block_on(notification_preferences(&client, edit))
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        self.0.block_on(owner()?.reactive_snapshot()).map_err(|_| {
            "Couldn’t load schedules. Check the background service and refresh.".into()
        })
    }

    fn trusted(&self, project: &str) -> bool {
        bruhs_core::workspace_trust::is_trusted(Path::new(project))
    }

    fn trusted_bruh(&self, agent: &str, project: &str) -> bool {
        self.trusted(project)
            || bruhs_core::reactive::ReactiveRuntime::default_path()
                .is_ok_and(|db| private_work(&db, agent, Path::new(project)))
    }

    fn runs(&self, agent: &str) -> Result<Vec<ReactiveRun>, String> {
        self.run_page(agent, None)
    }

    #[cfg(target_os = "macos")]
    fn scheduled_thread_runs(
        &self,
        agent: &str,
        thread: &str,
        before: Option<&str>,
    ) -> Result<Vec<ReactiveRun>, String> {
        for id in [Some(agent), Some(thread), before].into_iter().flatten() {
            bruhs_models::ids::validate_id(id).map_err(|_| "Invalid scheduled thread.")?;
        }
        self.0
            .block_on(owner()?.agent_thread_runs(agent, before, Some(thread)))
            .map_err(|_| "Couldn’t load this scheduled thread.".into())
    }
    fn room_messages(
        &self,
        room: &str,
        before: Option<&str>,
    ) -> Result<Vec<bruhs_models::crew::room::RoomMessage>, String> {
        bruhs_models::ids::validate_id(room).map_err(|_| "Invalid room ID.")?;
        self.0
            .block_on(owner()?.room_messages(room, before))
            .map_err(|_| "Couldn’t load this room.".into())
    }

    fn run_page(&self, agent: &str, before: Option<&str>) -> Result<Vec<ReactiveRun>, String> {
        bruhs_models::ids::validate_id(agent).map_err(|_| "Invalid agent ID.")?;
        self.0
            .block_on(owner()?.agent_runs(agent, before))
            .map_err(|_| "Couldn’t load run history. Showing recent records only.".into())
    }

    fn task_threads(
        &self,
        project: &str,
        query: &str,
    ) -> Result<Vec<bruhs_models::reactive::TaskThreadChoice>, String> {
        if !Path::new(project).is_absolute() || !self.trusted(project) {
            return Err("Select a trusted project before searching threads.".into());
        }
        self.0
            .block_on(owner()?.task_threads(project, query))
            .map_err(|_| "Couldn’t load threads. Check the project and try again.".into())
    }

    fn base_branches(&self, project: &str) -> Result<Vec<String>, String> {
        self.0
            .block_on(owner()?.task_base_branches(project))
            .map(|list| list.branches)
            .map_err(|_| "Couldn’t list branches. Check the project and try again.".into())
    }

    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        self.0
            .block_on(owner()?.task_models(project))
            .map_err(|_| "Couldn’t load models for this project.".into())
    }

    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        if !supported(&command) {
            return Err("Unsupported automation change.".into());
        }
        self.0
            .block_on(owner()?.reactive_command(&command))
            .map_err(|_| "Couldn’t confirm the change. Refresh before trying again.".into())
    }
}

fn supported(command: &ReactiveCommand) -> bool {
    if matches!(
        command,
        ReactiveCommand::ResumeAll
            | ReactiveCommand::ChatInTaskThread { .. }
            | ReactiveCommand::RunScheduledTask { .. }
            | ReactiveCommand::Apply {
                change: bruhs_models::reactive::ReactiveChange::DeleteSubscription { .. }
            }
    ) {
        return cfg!(target_os = "macos");
    }
    matches!(
        command,
        ReactiveCommand::SaveScheduledTask {
            signing_secret: None,
            destination: None
                | Some(
                    bruhs_models::reactive::TaskDestinationEdit::Existing { .. }
                        | bruhs_models::reactive::TaskDestinationEdit::Desktop { .. }
                ),
            ..
        } | ReactiveCommand::SetAutomationEnabled { .. }
            | ReactiveCommand::Chat { .. }
            | ReactiveCommand::StopBruh { .. }
            | ReactiveCommand::ResumeBruh { .. }
            | ReactiveCommand::StopAll
            | ReactiveCommand::SetBruh { .. }
            | ReactiveCommand::SetComputer { .. }
            | ReactiveCommand::DeleteRoom { .. }
            | ReactiveCommand::Apply {
                change: bruhs_models::reactive::ReactiveChange::SaveAgent { .. }
            }
            | ReactiveCommand::CreateRoom { .. }
            | ReactiveCommand::UpdateRoom { .. }
            | ReactiveCommand::PostRoom { .. }
            | ReactiveCommand::DecideProposal { .. }
            | ReactiveCommand::DecideApproval { .. }
            | ReactiveCommand::ApproveRun { .. }
            | ReactiveCommand::CancelRun { .. }
            | ReactiveCommand::AnswerOutbox { .. }
            | ReactiveCommand::DismissOutbox { .. }
    ) || matches!(command, ReactiveCommand::CreateBruh { access, .. } if *access == bruhs_models::crew::BruhAccess::default()
    )
}
