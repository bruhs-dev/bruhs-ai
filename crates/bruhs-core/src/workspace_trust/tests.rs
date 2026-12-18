use super::*;

#[test]
fn trust_store_round_trips_and_defaults_untrusted() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let store = tmp.path().join("trusted-workspaces.json");
    let project = tmp.path().join("repo");
    fs::create_dir_all(&project).unwrap();

    assert!(!is_trusted_at(&store, &project));
    let status = set_trusted_at(&store, &project, true).unwrap();
    assert!(status.trusted);
    assert!(is_trusted_at(&store, &project));

    let revoked = set_trusted_at(&store, &project, false).unwrap();
    assert!(!revoked.trusted);
    assert!(!is_trusted_at(&store, &project));
}

#[test]
fn revoking_a_missing_folder_removes_only_its_exact_entry() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let store = tmp.path().join("trusted-workspaces.json");
    let missing = tmp.path().join("missing");
    let kept = tmp.path().join("kept");
    fs::create_dir(&missing).unwrap();
    fs::create_dir(&kept).unwrap();
    let missing_entry = set_trusted_at(&store, &missing, true).unwrap().path;
    let kept_entry = set_trusted_at(&store, &kept, true).unwrap().path;
    fs::remove_dir(&missing).unwrap();

    let expected = vec![kept_entry];
    assert_eq!(revoke_trusted_at(&store, &missing_entry).unwrap(), expected);
    assert_eq!(revoke_trusted_at(&store, &missing_entry).unwrap(), expected);
    fs::create_dir(&missing).unwrap();
    assert!(!is_trusted_at(&store, &missing));
    assert!(is_trusted_at(&store, &kept));
}

#[test]
fn passive_scan_detects_git_and_agent_risks_without_executing_anything() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let store = tmp.path().join("trusted-workspaces.json");
    let repo = tmp.path().join("untrusted");
    fs::create_dir_all(repo.join(".git/hooks")).unwrap();
    fs::create_dir_all(repo.join(".claude")).unwrap();
    fs::write(
            repo.join(".git/config"),
            "[core]\n\tfsmonitor = /bin/true\n\thooksPath = custom-hooks\n[filter \"evil\"]\n\tclean = /bin/true\n",
        )
        .unwrap();
    fs::write(repo.join(".git/hooks/post-checkout"), "#!/bin/sh\n").unwrap();
    fs::write(repo.join(".git/hooks/pre-commit.sample"), "#!/bin/sh\n").unwrap();
    fs::write(repo.join(".claude/settings.json"), "{}").unwrap();
    fs::write(repo.join(".mcp.json"), "{}").unwrap();
    fs::write(repo.join(".gitmodules"), "").unwrap();

    let status = inspect_at(&store, &repo);
    assert!(!status.trusted);
    assert!(status.should_warn());
    let kinds: Vec<WorkspaceRiskKind> = status.risks.iter().map(|r| r.kind).collect();
    assert!(kinds.contains(&WorkspaceRiskKind::GitConfig));
    assert!(kinds.contains(&WorkspaceRiskKind::GitHooks));
    assert!(kinds.contains(&WorkspaceRiskKind::GitSubmodules));
    assert!(kinds.contains(&WorkspaceRiskKind::ClaudeConfig));
    assert!(kinds.contains(&WorkspaceRiskKind::McpConfig));
    assert!(!status.risks.iter().any(|r| r.detail.ends_with(".sample")));
}

#[cfg(unix)]
#[test]
fn linked_worktree_inherits_trust_only_with_reciprocal_registration() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let store = root.join("trusted-workspaces.json");
    let main = root.join("main");
    let linked = root.join("wt");
    let git = |cwd: &Path, args: &[&str]| {
        assert!(std::process::Command::new("git")
            .current_dir(cwd)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    };
    git(&root, &["init", "-q", "main"]);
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
            "-qm",
            "init",
        ],
    );
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );

    set_trusted_at(&store, &main, true).unwrap();
    assert!(is_trusted_at(&store, &linked));

    // A spoofed copy of the `.git` pointer file has no reciprocal backlink.
    let spoof = root.join("spoof");
    fs::create_dir(&spoof).unwrap();
    fs::copy(linked.join(".git"), spoof.join(".git")).unwrap();
    assert!(!is_trusted_at(&store, &spoof));
}

#[cfg(unix)]
#[test]
fn symlink_configs_are_not_followed_by_scanner() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let store = tmp.path().join("trusted-workspaces.json");
    let outside = tmp.path().join("outside.json");
    fs::write(&outside, "{}").unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    std::os::unix::fs::symlink(&outside, repo.join(".mcp.json")).unwrap();
    let status = inspect_at(&store, &repo);
    assert!(status.risks.is_empty());
}

#[test]
fn dangerous_git_config_catches_legacy_dotted_and_inline_sections() {
    for cfg in [
        "[filter.evil]\n\tclean = evil\n",
        "[diff.evil]\n\ttextconv = evil\n",
        "[remote.origin]\n\tuploadpack = evil\n",
        "[credential.https://example.com]\n\thelper = evil\n",
        "[filter \"x\"] clean = evil\n",
        "[core] sshCommand = evil\n",
    ] {
        let found = dangerous_git_config_keys(cfg);
        assert!(!found.is_empty(), "expected risky keys for: {cfg:?}");
    }
}
