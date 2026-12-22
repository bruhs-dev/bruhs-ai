use super::server_client::ServerClient;
use bruhs_core::worktrees::locations;
use bruhs_desktop::{power::Rules, server_errors::friendly};
use bruhs_models::delivery::{DeliveryPreferences, SetDeliveryPreference};
use bruhs_peel::chat::CodeHost;
use std::path::{Path, PathBuf};
use tokio::runtime::Handle;

pub(super) struct Host {
    runtime: Handle,
    background: Rules,
}

impl Host {
    pub(super) fn new(runtime: Handle, background: Rules) -> Self {
        Self {
            runtime,
            background,
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "../project_icon.rs"]
mod project_icon;

impl CodeHost for Host {
    #[cfg(target_os = "macos")]
    fn project_image(&self, path: &Path) -> Result<Vec<u8>, String> {
        project_icon::thumbnail(path).map_err(|error| error.to_string())
    }

    #[cfg(target_os = "macos")]
    fn create_project_folder(&self, path: &Path, home: &Path) -> Result<PathBuf, String> {
        bruhs_core::files::create_project_folder(path, home).map_err(|error| error.to_string())
    }

    #[cfg(target_os = "macos")]
    fn clone_project(&self, base: &Path, remote: &str, grouped: bool) -> Result<PathBuf, String> {
        self.runtime
            .block_on(bruhs_core::git::clone_project(base, remote, grouped))
            .map_err(|e| e.to_string())
    }

    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        self.runtime
            .block_on(ServerClient::workbench_client().delivery_preferences(None))
            .map_err(|e| friendly(&e))
    }

    fn set_delivery(&self, change: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        self.runtime
            .block_on(ServerClient::workbench_client().set_delivery_preference(change))
            .map_err(|e| friendly(&e))
    }

    fn worktree_folder(&self) -> Result<PathBuf, String> {
        locations::active().map_err(|e| e.to_string())
    }

    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String> {
        locations::choose_folder(folder).map_err(|e| e.to_string())
    }

    fn background_paused(&self) -> bool {
        self.background.pauses_now()
    }

    fn fetch_checkout(&self, project: &Path) -> Result<bool, String> {
        if !project.join(".git").exists() || !bruhs_core::workspace_trust::is_trusted(project) {
            return Ok(false);
        }
        self.runtime
            .block_on(bruhs_core::git::fetch_project_remote(project))
            .map(|()| true)
            .map_err(|e| e.to_string())
    }

    fn fast_forward_checkout(&self, project: &Path) -> Result<bool, String> {
        self.runtime
            .block_on(bruhs_core::git::fast_forward_clean_default(project))
            .map_err(|e| e.to_string())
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
        let host = Host::new(runtime.handle().clone(), Rules::default());
        assert_eq!(host.fetch_checkout(folder.path()), Ok(false));
        assert!(!host.background_paused(), "no rule, no pause");
    }
}
