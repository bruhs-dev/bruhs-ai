use super::*;

fn task() -> NewTask {
    NewTask {
        title: "Implement change".into(),
        project_path: "/tmp/project".into(),
        prompt: "Fix the bug".into(),
        model: "codex/default".into(),
        effort: None,
        execution_timeout_seconds: None,
        permission_mode: PermissionMode::Default,
        isolation: Isolation::Shared,
        spec_id: None,
    }
}

#[test]
fn effort_is_validated_for_the_runtime_and_legacy_requests_keep_default() {
    let mut task = task();
    let legacy = serde_json::to_value(&task).unwrap();
    assert!(legacy.get("effort").is_none());
    assert!(serde_json::from_value::<NewTask>(legacy)
        .unwrap()
        .effort
        .is_none());
    for level in crate::logic::run_place::CLAUDE_EFFORTS {
        task.effort = Some(level.into());
        validate_new_task(&task).unwrap();
    }
    task.effort = Some("turbo".into());
    assert!(validate_new_task(&task).is_err());
    task.effort = Some("high".into());
    task.model = "opencode/custom/local-model".into();
    assert!(validate_new_task(&task)
        .unwrap_err()
        .contains("provider default"));
    task.effort = None;
    validate_new_task(&task).unwrap();
}

#[test]
fn reject_blank_prompt_before_starting_a_process() {
    let mut task = task();
    task.prompt = "  ".into();
    assert!(validate_new_task(&task).is_err());
}

#[test]
fn child_may_only_narrow_parent_access() {
    assert!(!narrower(PermissionMode::Plan, PermissionMode::AcceptEdits));
    assert!(narrower(PermissionMode::Default, PermissionMode::Plan));
    assert!(narrower(
        PermissionMode::AcceptEdits,
        PermissionMode::Default
    ));
}
