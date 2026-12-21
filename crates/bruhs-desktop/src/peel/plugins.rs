use super::{
    automations::owner,
    server_client::{ServerClient, ServerError},
};
use bruhs_models::apps::AppsListing;
use bruhs_peel::chat::plugins::{Failure, Operation, Outcome};

pub(super) struct Host(pub(super) tokio::runtime::Handle);

fn failure(error: ServerError) -> Failure {
    match error {
        ServerError::Status { code, .. } => match code.as_u16() {
            401 | 403 => Failure::Denied,
            404 | 405 => Failure::Unsupported,
            400 | 409 | 422 => Failure::Refused,
            _ => Failure::Unknown,
        },
        ServerError::Transport { .. } | ServerError::Client(_) => Failure::Offline,
        _ => Failure::Unknown,
    }
}
async fn apply(client: &ServerClient, change: &Operation) -> Result<Outcome, ServerError> {
    match change {
        Operation::Test(id) => {
            return client
                .test_app_account(id)
                .await
                .map(|test| Outcome::Tested(test.ok))
        }
        Operation::Connect(form) => {
            client.connect_app(form).await?;
        }
        Operation::Replace(id, form) => {
            client.replace_app_token(id, form).await?;
        }
        Operation::Disconnect(id) => client.delete_vault_entry(id).await?,
        Operation::Grant { agent, grant, on } => client.set_app_grant(agent, grant, *on).await?,
    }
    Ok(Outcome::Changed)
}

impl bruhs_peel::chat::plugins::Host for Host {
    fn list(&self) -> Result<AppsListing, Failure> {
        self.0
            .block_on(owner().map_err(|_| Failure::Offline)?.apps_listing())
            .map_err(failure)
    }
    fn apply(&self, change: &Operation) -> Result<Outcome, Failure> {
        self.0
            .block_on(apply(&owner().map_err(|_| Failure::Offline)?, change))
            .map_err(failure)
    }
}

#[cfg(test)]
#[path = "plugins/tests.rs"]
mod tests;
