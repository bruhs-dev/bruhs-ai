use bruhs_core::workspace_trust;
use bruhs_models::workspace_trust::WorkspaceTrustStatus;
use bruhs_peel::chat::WorkspaceTrustHost;
use std::path::Path;

pub(super) struct Host;

impl WorkspaceTrustHost for Host {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        workspace_trust::inspect(path)
    }

    fn trust(&self, path: &Path) -> Result<WorkspaceTrustStatus, String> {
        workspace_trust::set_trusted(path, true).map_err(|error| error.to_string())
    }

    fn trusted(&self) -> Result<Vec<String>, String> {
        workspace_trust::list_trusted().map_err(|error| error.to_string())
    }

    fn revoke(&self, path: &str) -> Result<Vec<String>, String> {
        workspace_trust::revoke_trusted(path).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{workspace_trust, Host, WorkspaceTrustHost};
    use bruhs_models::workspace_trust::WorkspaceRiskKind;
    use std::{env, fs, process::Command};

    const CHILD: &str = "BRUHS_PEEL_TRUST_CHILD";
    const STORE: &str = "BRUHS_WORKSPACE_TRUST_FILE";

    fn in_child(test: &str) -> bool {
        if env::var_os(CHILD).is_some() {
            return true;
        }
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let module = module_path!()
            .split_once("::")
            .map_or(module_path!(), |(_, rest)| rest);
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
            .current_dir(&root)
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", &root)
            .env(STORE, root.join("trusted-workspaces.json"))
            .status()
            .unwrap();
        assert!(status.success());
        false
    }

    #[test]
    fn trusting_a_risky_folder_writes_the_shared_store() {
        if !in_child("trusting_a_risky_folder_writes_the_shared_store") {
            return;
        }
        let home = env::current_dir().unwrap();
        let project = home.join("repo");
        fs::create_dir(&project).unwrap();
        fs::write(project.join(".mcp.json"), r#"{"mcpServers":{}}"#).unwrap();
        let status = Host.inspect(&project);
        assert!(status.should_warn(), "{status:?}");
        assert!(status
            .risks
            .iter()
            .any(|risk| risk.kind == WorkspaceRiskKind::McpConfig));
        assert!(!workspace_trust::is_trusted(&project));
        let saved = Host.trust(&project).unwrap();
        assert!(saved.trusted && !saved.should_warn());
        assert!(workspace_trust::is_trusted(&project));
        assert!(!Host.inspect(&project).should_warn());
        let store = fs::read_to_string(env::var_os(STORE).unwrap()).unwrap();
        assert!(store.contains("repo"), "{store}");
    }

    #[test]
    fn a_store_that_cannot_be_written_reports_why() {
        if !in_child("a_store_that_cannot_be_written_reports_why") {
            return;
        }
        let home = env::current_dir().unwrap();
        let project = home.join("repo");
        fs::create_dir(&project).unwrap();
        fs::create_dir(env::var_os(STORE).unwrap()).unwrap();
        let error = Host.trust(&project).unwrap_err();
        assert!(!error.is_empty());
        assert!(!workspace_trust::is_trusted(&project));
    }

    #[test]
    fn trusted_folders_list_and_revoke_from_the_shared_store() {
        if !in_child("trusted_folders_list_and_revoke_from_the_shared_store") {
            return;
        }
        let home = env::current_dir().unwrap();
        let project = home.join("repo");
        fs::create_dir(&project).unwrap();
        assert_eq!(Host.trusted().unwrap(), Vec::<String>::new());
        let saved = Host.trust(&project).unwrap();
        assert_eq!(Host.trusted().unwrap(), std::slice::from_ref(&saved.path));
        assert_eq!(Host.revoke(&saved.path).unwrap(), Vec::<String>::new());
        assert!(!workspace_trust::is_trusted(&project));
        assert_eq!(Host.trusted().unwrap(), Vec::<String>::new());
    }
}
