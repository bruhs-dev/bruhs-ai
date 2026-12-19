use super::*;
use std::{env, fs, process::Command};

const CHILD: &str = "BRUHS_PEEL_RUNTIME_MODELS_CHILD";

fn ids(listing: &RuntimeModels) -> Vec<&str> {
    listing.models.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn peel_runtime_models_follow_each_folders_availability_and_acp_instances() {
    let Some(root) = env::var_os(CHILD) else {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let name = format!(
            "{}::peel_runtime_models_follow_each_folders_availability_and_acp_instances",
            module_path!().split_once("::").unwrap().1
        );
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, &root)
            .env("BRUHS_WORKBENCH_DIR", root.join("workbench"))
            .status()
            .unwrap();
        assert!(status.success() && root.join("verified").exists());
        return;
    };
    let root = std::path::PathBuf::from(root);
    let workbench = root.join("workbench");
    let (project, other) = (root.join("project"), root.join("other"));
    for dir in [&workbench, &project, &other] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(
        workbench.join("agents.json"),
        r#"{"acp":[
            {"id":"local","name":"Local","command":"/bin/echo","models":["fast"],"enabled":true},
            {"id":"off","name":"Off","command":"/bin/echo","enabled":false}
        ]}"#,
    )
    .unwrap();
    ProviderAvailability::set_enabled(AgentProvider::Grok, false).unwrap();
    ProviderAvailability::set_project_override(&project, "grok", Some(true)).unwrap();
    ProviderAvailability::set_project_override(&project, "cursor", Some(false)).unwrap();
    ProviderAvailability::set_project_override(&project, "acp/off", Some(true)).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let host = Host(runtime.handle().clone());

    assert_eq!(
        host.disabled(&project).unwrap(),
        HashSet::from([AgentProvider::Cursor])
    );
    assert_eq!(
        host.disabled(&other).unwrap(),
        HashSet::from([AgentProvider::Grok])
    );
    let listing = host.list(AgentProvider::Acp, &project);
    assert_eq!(ids(&listing), ["acp/local/fast", "acp/off/default"]);
    assert_eq!(listing.models[0].label, "Local: fast");
    assert_eq!(listing.error, None);
    assert_eq!(
        ids(&host.list(AgentProvider::Acp, &other)),
        ["acp/local/fast"]
    );
    let mut kiro = bruhs_models::agent_extensions::AcpInstance::kiro(
        "kiro".into(),
        "Kiro".into(),
        "/bin/echo",
    );
    kiro.enabled = false;
    let mut config: serde_json::Value =
        serde_json::from_slice(&fs::read(workbench.join("agents.json")).unwrap()).unwrap();
    config["acp"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::to_value(&kiro).unwrap());
    fs::write(workbench.join("agents.json"), config.to_string()).unwrap();
    assert_eq!(host.kiro_agents("kiro"), Some(KiroAgents::default()));
    assert_eq!(host.kiro_agents("local"), None);
    assert_eq!(host.kiro_agents("missing"), None);
    let cursor = host.list(AgentProvider::Cursor, &project);
    assert!(cursor.models.is_empty());
    assert!(cursor.error.is_some_and(|e| e.contains("Cursor")));

    fs::write(workbench.join("agents.json"), "{").unwrap();
    let broken = host.list(AgentProvider::Acp, &project);
    assert!(broken.models.is_empty());
    assert!(broken
        .error
        .is_some_and(|e| e.starts_with("Could not read ACP agents: ")));
    fs::write(root.join("verified"), "").unwrap();
}
