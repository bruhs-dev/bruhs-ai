use super::{
    server_client::{ServerClient, ServerError},
    AppState, Arc, Handle,
};
use bruhs_models::vault as model;
use bruhs_peel::{
    VaultHost, VaultOperation as Op, VaultProblem as Problem, VaultReply as Reply, VaultRequest,
};

#[path = "vault/accounts.rs"]
pub(super) mod accounts;
#[path = "vault/sources.rs"]
mod sources;
pub(super) struct Host {
    pub(super) runtime: Handle,
    pub(super) app: Arc<AppState>,
}

impl VaultHost for Host {
    fn providers(
        &self,
        request: &bruhs_peel::secret_sources::Request,
    ) -> bruhs_peel::secret_sources::Outcome {
        use bruhs_peel::secret_sources::Error;
        let client = ServerClient::workbench_client()
            .local_owner_client()
            .map_err(|_| Error::Unavailable)?;
        if client.owner_token().is_none() {
            return Err(Error::Unavailable);
        }
        self.runtime
            .block_on(client.vault_listing())
            .map_err(|_| Error::Unavailable)?;
        sources::execute(&self.runtime, request)
    }
    fn vault(&self, request: &VaultRequest) -> Result<Reply, Problem> {
        let client = ServerClient::workbench_client()
            .local_owner_client()
            .map_err(|_| Problem::OwnerOnly)?;
        if client.owner_token().is_none() {
            return Err(Problem::OwnerOnly);
        }
        self.runtime.block_on(async {
            let result = execute(&client, request).await;
            let manager = self.app.secrets();
            match (&request.operation, &result) {
                (_, Ok(Reply::Saved(entry))) => manager.refresh_saved_requests(&entry.name).await,
                (Op::Delete(entry), Ok(Reply::Deleted)) => {
                    manager.forget_attention([entry.id.as_str()]);
                    manager.refresh_saved_requests(&entry.name).await;
                }
                (Op::Create(body), Err(Problem::Uncertain)) => {
                    manager.refresh_saved_requests(&body.name).await
                }
                (Op::Update(entry, _) | Op::Delete(entry), Err(Problem::Uncertain)) => {
                    manager.refresh_saved_requests(&entry.name).await
                }
                _ => {}
            }
            result
        })
    }
}

fn problem(error: &ServerError, writing: bool) -> Problem {
    if matches!(error,ServerError::Status{code,..} if *code==reqwest::StatusCode::FORBIDDEN || *code==reqwest::StatusCode::UNAUTHORIZED)
    {
        return Problem::OwnerOnly;
    }
    if writing && (error.vault_may_have_landed() || matches!(error, ServerError::Decode { .. })) {
        return Problem::Uncertain;
    }
    if error.is_not_found() {
        return Problem::Changed;
    }
    let message = error.vault_message();
    let safe = [
        model::PROJECT_MISSING,
        model::BRUH_MISSING,
        model::DUPLICATE_NAME,
        model::VAULT_UNREACHABLE,
        model::INVALID_ENTRY,
        model::ENTER_PASSWORD,
        model::REFERENCE_SHAPE,
        model::ORIGIN_FIXED,
        model::KIND_FIXED,
    ];
    if message == model::ENTRY_CHANGED {
        return Problem::Changed;
    }
    Problem::Failed(
        safe.into_iter()
            .find(|known| *known == message)
            .unwrap_or(model::VAULT_FAILED),
    )
}

async fn execute(client: &ServerClient, request: &VaultRequest) -> Result<Reply, Problem> {
    let fresh = client.vault_listing().await.map_err(|error| {
        if error.is_not_found() {
            Problem::OldService
        } else {
            problem(&error, false)
        }
    })?;
    request.verify(&fresh)?;
    match &request.operation {
        Op::List => Ok(Reply::Listed(fresh)),
        Op::Create(body) => {
            let entry = client
                .create_vault_entry(body)
                .await
                .map_err(|error| problem(&error, true))?;
            if entry.name != body.name || entry.id.is_empty() {
                return Err(Problem::Uncertain);
            }
            Ok(Reply::Saved(Box::new(entry)))
        }
        Op::Update(old, body) => {
            let entry = client
                .update_vault_entry(&old.id, body)
                .await
                .map_err(|error| problem(&error, true))?;
            if entry.id != old.id || entry.name != old.name || entry.scope != old.scope {
                return Err(Problem::Uncertain);
            }
            Ok(Reply::Saved(Box::new(entry)))
        }
        Op::Check(entry) => client
            .check_vault_entry(&entry.id)
            .await
            .map(|result| Reply::Checked(result.ok))
            .map_err(|error| problem(&error, false)),
        Op::Delete(entry) => match client.delete_vault_entry(&entry.id).await {
            Ok(()) => Ok(Reply::Deleted),
            Err(error) if error.is_not_found() => Ok(Reply::Deleted),
            Err(error) => Err(problem(&error, true)),
        },
    }
}

#[cfg(test)]
#[path = "vault/tests.rs"]
mod tests;
