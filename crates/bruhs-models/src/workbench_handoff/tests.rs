use super::*;
#[test]
fn handoff_keeps_the_selected_access_model_directory_and_context() {
    for permission in [
        PermissionMode::Plan,
        PermissionMode::Default,
        PermissionMode::AcceptEdits,
        PermissionMode::BypassPermissions,
    ] {
        let task = from_chat(
            "Fix parser",
            "/project/worktree",
            crate::agent::DEFAULT_AGENT_MODEL,
            permission,
            Some("high"),
            "user: fix the parser\nassistant: findings",
        )
        .unwrap();
        assert_eq!(task.permission_mode, permission);
        assert_eq!(task.project_path, "/project/worktree");
        assert_eq!(task.model, crate::agent::DEFAULT_AGENT_MODEL);
        assert_eq!(task.effort.as_deref(), Some("high"));
        assert!(task
            .prompt
            .contains("user: fix the parser\nassistant: findings"));
        assert!(matches!(task.isolation, Isolation::Shared));
    }
    assert!(from_chat(
        "Missing folder",
        "",
        crate::agent::DEFAULT_AGENT_MODEL,
        PermissionMode::Plan,
        None,
        "context"
    )
    .is_err());
}
