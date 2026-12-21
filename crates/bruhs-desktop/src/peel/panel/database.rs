use super::{project_root, Tools};
use bruhs_models::database::*;
use bruhs_peel::panel::database::{Command, Reply};

const CHANGE: &str =
    "Couldn’t confirm this change. Refresh the project’s connections and check the saved settings.";
const READ: &str =
    "Couldn’t read the database. Check the connection and read-only query, then refresh.";
const STALE: &str =
    "This connection no longer matches the selected project. Refresh and try again.";

fn verified(project: &str, grant: &DatabaseGrant, connections: &[DatabaseConnection]) -> bool {
    let mut found = connections.iter().filter(|c| c.id == grant.id);
    found.next().is_some_and(|c| {
        c.project_path == project
            && c.revision == grant.expected_revision
            && c.agent_access != grant.enabled
    }) && found.next().is_none()
}

pub(super) fn run(host: &Tools, project: &str, request: Command) -> Result<Reply, String> {
    let client = super::super::automations::owner()?;
    if let Command::Cancel(id) = request {
        return host
            .0
            .block_on(client.cancel_database_query(id))
            .map(|()| Reply::Cancelled)
            .map_err(|_| "Couldn’t confirm cancellation.".into());
    }
    project_root(project)?;
    host.0.block_on(async {
        match request {
            Command::List => client
                .databases(project)
                .await
                .map(Reply::Connections)
                .map_err(|_| {
                    "Couldn’t load connections. Check the background service and refresh.".into()
                }),
            Command::Tables(c) if c.project_path == project => client
                .database_tables(project, &c)
                .await
                .map(Reply::Tables)
                .map_err(|_| READ.into()),
            Command::Query(query) => client
                .database_query(&ProjectDatabaseQuery {
                    project_path: project.into(),
                    query,
                })
                .await
                .map(Reply::Rows)
                .map_err(|_| READ.into()),
            Command::Browse(browse) => client
                .database_browse(&ProjectDatabaseBrowse {
                    project_path: project.into(),
                    browse,
                })
                .await
                .map(Reply::Rows)
                .map_err(|_| READ.into()),
            Command::Describe(browse) => client
                .database_describe(&ProjectDatabaseBrowse {
                    project_path: project.into(),
                    browse,
                })
                .await
                .map(Reply::Rows)
                .map_err(|_| READ.into()),
            Command::Grant(grant) => {
                let connections = client.databases(project).await.map_err(|_| STALE)?;
                if !verified(project, &grant, &connections) {
                    return Err(STALE.into());
                }
                client
                    .database_grant(&grant)
                    .await
                    .map(Reply::Saved)
                    .map_err(|_| CHANGE.into())
            }
            Command::Save(mut save) if save.project_path == project => {
                let result = client.save_database(&save).await;
                if let Some(password) = save.password.take() {
                    drop(peel::SecretText::new(password));
                }
                result.map(Reply::Saved).map_err(|_| CHANGE.into())
            }
            _ => Err(STALE.into()),
        }
    })
}

#[cfg(test)]
#[path = "database/tests.rs"]
mod tests;
