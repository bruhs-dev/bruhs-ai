use super::*;
use serde_json::json;

#[tokio::test]
async fn restart_finds_the_checkout_after_the_last_thread_is_deleted() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let repo = dir.path().join("project");
    let tree = dir.path().join("worktrees/project/bruhs-abc");
    let file = dir.path().join("workspace.json");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=t@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "init"]);
    git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "bruhs/abc",
        tree.to_str().unwrap(),
    ]);
    git(&["config", "branch.bruhs/abc.bruhs-thread", "bruhs/abc"]);
    let request = json!({"thread_id":"abc","path":tree,"project":repo,"branch":"bruhs/abc",
            "identity":"saved-at-deletion","keep_when":"uncommitted-changes"});
    let mut state = json!({"threads":[],"archived_threads":[],"cleanup_deleted_worktrees":true,
            "pending_worktree_cleanups":[request]});
    std::fs::write(&file, state.to_string()).unwrap();
    let restarted = Workspace::load_candidates(&file, None).await.unwrap();
    assert_eq!(
        restarted.len(),
        1,
        "lost checkout after deleting the last thread"
    );
    assert_eq!(restarted[0].path, resolve(&tree));
    assert_eq!(restarted[0].branch.as_deref(), Some("bruhs/abc"));
    state["pending_worktree_cleanups"] = json!([]);
    std::fs::write(&file, state.to_string()).unwrap();
    assert!(Workspace::load_candidates(&file, None)
        .await
        .unwrap()
        .is_empty());
}

#[test]
fn only_related_idle_chats_share_a_cleanup_candidate() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("tree");
    let member = |id: &str| {
        json!({"id":id,"worktree_path":path,"project_path":dir.path(),
            "branch":"topic","updated_at_ms":DAY,"settled":true,"settled_at_ms":DAY})
    };
    let mut state = json!({"threads":[member("parent"),member("side"),member("grandchild")],
            "worktree_retention":{"unchanged":true,"settled_days":0,"inactive_days":2},
            "thread_origins":{"side":{"side_chat":"parent"},"grandchild":{"side_chat":"side"}}});
    let candidates = |state: &serde_json::Value| {
        serde_json::from_value::<Workspace>(state.clone())
            .unwrap()
            .candidates()
    };
    let c = candidates(&state).pop().unwrap();
    assert_eq!(c.id.as_str(), "parent");
    assert_eq!(c.members.len(), 3);
    assert_eq!(c.eligible(DAY + GRACE - 1), (false, false, false));
    assert_eq!(c.eligible(DAY + GRACE), (true, true, false));
    state["threads"][2]["settled_at_ms"] = (DAY + GRACE).into();
    assert_eq!(
        candidates(&state)[0].eligible(DAY + GRACE),
        (false, false, false)
    );
    state["threads"][1]["cleanup_busy"] = true.into();
    assert!(candidates(&state).is_empty());
    state["threads"][1]["cleanup_busy"] = false.into();
    state["thread_origins"]["side"] = json!({"handoff":"parent"});
    assert!(candidates(&state).is_empty());
    state["thread_origins"]["side"] = json!({"side_chat":"grandchild"});
    assert!(candidates(&state).is_empty());
}

#[test]
fn a_registered_project_inside_a_checkout_keeps_it_after_it_leaves_recents() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let tree = dir.path().join("tree");
    let ws: Workspace = serde_json::from_value(json!({
            "threads":[{"id":"owner","branch":"topic","project_path":dir.path(),"worktree_path":tree,"updated_at_ms":DAY}],
            "worktree_retention":{"inactive_days":1},
            "project_list":{"entries":[{"path":tree.join("nested")}]}
        })).unwrap();
    assert!(ws.candidates().is_empty());
}

#[test]
fn inactive_uses_the_last_activity_and_unchanged_requires_settlement_or_archive() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let t = json!({"id":"t","worktree_path":dir.path().join("checkout"),"project_path":dir.path(),
            "branch":"topic","updated_at_ms":DAY});
    let mut state = json!({"threads":[t],"worktree_retention":{"inactive_days":2,"unchanged":true,"merged":true}});
    let ws: Workspace = serde_json::from_value(state.clone()).unwrap();
    let c = ws.candidates().pop().unwrap();
    assert_eq!(c.eligible(DAY * 3), (false, false, true));
    assert_eq!(c.eligible(DAY * 3 + 1), (true, false, true));
    state["archived_threads"] = json!([{"thread":state["threads"][0]}]);
    state["threads"] = json!([]);
    let ws: Workspace = serde_json::from_value(state.clone()).unwrap();
    assert_eq!(ws.candidates()[0].eligible(DAY * 3), (false, true, true));
    state["project_defaults"][dir.path().to_str().unwrap()] = json!({"cleanup_mode":"off"});
    let ws: Workspace = serde_json::from_value(state).unwrap();
    assert!(ws.candidates().is_empty());
}
