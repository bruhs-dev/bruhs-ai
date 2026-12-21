use super::{project_root, Tools};
use bruhs_models::api_client::ApiCredentialInput;
use bruhs_peel::panel::api::{Command, Reply};

const CHANGED: &str =
    "The API collection changed or couldn’t be saved. Check the project file before retrying.";
const LOAD:&str="Couldn’t read the project API collection and approvals. Check the background service and reload.";
const SEND: &str =
    "Couldn’t confirm the request. Check the destination and remote state before trying again.";

pub(super) fn run(tools: &Tools, project: &str, command: Command) -> Result<Reply, String> {
    let client = super::super::automations::owner()?;
    if let Command::Cancel(id) = command {
        return tools
            .0
            .block_on(client.cancel_api_request(id))
            .map(|()| Reply::Cancelled)
            .map_err(|_| "Couldn’t confirm cancellation.".into());
    }
    project_root(project)?;
    tools.0.block_on(async {
        Ok(match command {
            Command::Load => {
                let (snapshot, proposals) = tokio::try_join!(
                    client.api_collection(project),
                    client.api_proposals(project)
                )
                .map_err(|_| LOAD)?;
                Reply::Loaded(snapshot, proposals)
            }
            Command::Proposals => {
                Reply::Proposals(client.api_proposals(project).await.map_err(|_| LOAD)?)
            }
            Command::Save(s) if s.project_path == project => {
                Reply::Saved(client.save_api_collection(&s).await.map_err(|_| CHANGED)?)
            }
            Command::Execute(request) if request.project_path == project => {
                Reply::Sent(client.send_api_request(&request).await.map_err(|_| SEND)?)
            }
            Command::Decide(d) if d.project_path == project => {
                Reply::Decided(Box::new(client.decide_api_proposal(&d).await.map_err(
                    |_| "Couldn’t confirm this decision. Refresh the approvals before retrying.",
                )?))
            }
            Command::Credential { name, value } => {
                let mut request = ApiCredentialInput {
                    project_path: project.into(),
                    name,
                    value: value.into_unprotected(),
                };
                let result = client.save_api_credential(&request).await;
                drop(peel::SecretText::new(std::mem::take(&mut request.value)));
                result.map_err(|_| {
                    "Couldn’t save the credential. Check your keychain and try again."
                })?;
                Reply::CredentialSaved
            }
            _ => return Err(CHANGED.into()),
        })
    })
}
#[cfg(test)]
#[path = "api/tests.rs"]
mod tests;
