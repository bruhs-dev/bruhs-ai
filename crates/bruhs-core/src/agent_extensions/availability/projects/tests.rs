use super::*;

#[test]
fn overrides_are_independent_and_reset_to_the_current_environment() {
    let store = bruhs_os::temp::tempdir().unwrap();
    let first = bruhs_os::temp::tempdir().unwrap();
    let other = bruhs_os::temp::tempdir().unwrap();
    let (root, a, b) = (store.path(), first.path(), other.path());
    let provider = AgentProvider::Codex;
    ProviderAvailability::set_at(root, provider, false).unwrap();
    let agent: bruhs_models::agent_extensions::AcpInstance =
        serde_json::from_value(serde_json::json!({
            "id":"lab","name":"Lab","command":"agent","enabled":true
        }))
        .unwrap();
    for (scope, id, value) in [
        (a, "codex", true),
        (a, "acp/lab", false),
        (b, "claude", false),
    ] {
        save(root, scope, id, Some(value)).unwrap();
    }
    let all = ProviderAvailability::load_at(root).unwrap();
    let scoped = all.for_project(a);
    assert!(scoped.enabled(provider));
    assert!(!scoped.acp_enabled(&agent));
    assert_eq!(scoped.project_override("codex"), Some(true));
    assert!(!scoped.for_project(b).enabled(provider));
    assert!(scoped.for_project(b).acp_enabled(&agent));
    assert!(!scoped.for_project(b).enabled(AgentProvider::Claude));
    assert!(all.enabled(AgentProvider::Claude));
    save(root, a, "codex", None).unwrap();
    let scoped = ProviderAvailability::load_at(root).unwrap().for_project(a);
    assert!(!scoped.enabled(provider));
    assert_eq!(scoped.project_override("codex"), None);
    assert!(!scoped.acp_enabled(&agent));
    ProviderAvailability::set_at(root, provider, true).unwrap();
    assert!(ProviderAvailability::load_at(root)
        .unwrap()
        .for_project(a)
        .enabled(provider));
}

#[test]
fn linked_checkout_inherits_registered_main_then_applies_its_own_switches() {
    let temporary = bruhs_os::temp::tempdir().unwrap();
    let dir = temporary.path().canonicalize().unwrap();
    let main = dir.join("repo");
    let linked = dir.join("feature");
    let git = |cwd: &Path, args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    };
    git(&dir, &["init", "repo"]);
    git(
        &main,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "-m",
            "initial",
        ],
    );
    git(
        &main,
        &["worktree", "add", "--detach", linked.to_str().unwrap()],
    );
    let root = dir.join("prefs");
    save(&root, &main, "codex", Some(false)).unwrap();
    let available = ProviderAvailability::load_at(&root)
        .unwrap()
        .for_project(&linked);
    assert!(!available.enabled(AgentProvider::Codex));
    assert_eq!(available.project_override("codex"), None);
    save(&root, &linked, "codex", Some(true)).unwrap();
    let available = ProviderAvailability::load_at(&root).unwrap();
    assert!(available.for_project(&linked).enabled(AgentProvider::Codex));
    assert!(!available.for_project(&main).enabled(AgentProvider::Codex));
    // A copied .git pointer has no reciprocal registration.
    let other = dir.join("other");
    fs::create_dir(&other).unwrap();
    fs::copy(linked.join(".git"), other.join(".git")).unwrap();
    assert!(available.for_project(&other).enabled(AgentProvider::Codex));
}
