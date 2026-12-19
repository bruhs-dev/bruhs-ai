use super::server_client::ServerClient;
use bruhs_core::worktrees::locations;
use bruhs_models::delivery::{DeliveryPreferences, SetDeliveryPreference};
use bruhs_peel::chat::CodeHost;
use std::path::{Path, PathBuf};
use tokio::runtime::Handle;

pub(super) struct Host(pub Handle);

fn friendly(error: &impl std::fmt::Display) -> String {
    let raw = error.to_string();
    let lower = raw.to_ascii_lowercase();
    if [
        "error sending request",
        "connection refused",
        "failed to connect",
        "could not connect",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        "Local server unavailable.".to_owned()
    } else {
        raw
    }
}

impl CodeHost for Host {
    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        self.0
            .block_on(ServerClient::workbench_client().delivery_preferences(None))
            .map_err(|e| friendly(&e))
    }

    fn set_delivery(&self, change: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        self.0
            .block_on(ServerClient::workbench_client().set_delivery_preference(change))
            .map_err(|e| friendly(&e))
    }

    fn worktree_folder(&self) -> Result<PathBuf, String> {
        locations::active().map_err(|e| e.to_string())
    }

    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String> {
        locations::choose_folder(folder).map_err(|e| e.to_string())
    }

    fn refresh_checkout(&self, project: &Path) -> Result<bool, String> {
        if !project.join(".git").exists() || !bruhs_core::workspace_trust::is_trusted(project) {
            return Ok(false);
        }
        self.0.block_on(async {
            bruhs_core::git::fetch_project_remote(project)
                .await
                .map_err(|e| e.to_string())?;
            bruhs_core::git::fast_forward_clean_default(project)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_host_names_an_unreachable_server_plainly() {
        assert_eq!(
            friendly(&"error sending request for url (http://127.0.0.1:3001/)"),
            "Local server unavailable."
        );
        assert_eq!(friendly(&"Not found"), "Not found");
    }

    #[test]
    fn code_host_skips_folders_that_are_not_trusted_checkouts() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let folder = bruhs_os::temp::tempdir().unwrap();
        let host = Host(runtime.handle().clone());
        assert_eq!(host.refresh_checkout(folder.path()), Ok(false));
    }
}
