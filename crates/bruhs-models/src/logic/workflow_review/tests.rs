use super::*;
use crate::WorkflowOperation;

fn task(title: &str) -> WorkflowOperation {
    WorkflowOperation::CreateTask {
        title: title.into(),
    }
}

#[test]
fn previews_wait_newest_first_and_the_pages_own_dry_run_is_left_out() {
    let mut state = AutomationState::default();
    state
        .permissions
        .set(AgentDomain::Tasks, AgentAccess::Write, true);
    let older = state.create_workflow("Older", vec![task("a")], 1);
    let shown = state.create_workflow("Shown", vec![task("b")], 2);
    let newer = state.create_workflow("Newer", vec![task("c")], 3);
    let declined = state.create_workflow("Declined", vec![task("d")], 4);
    for id in [&older, &shown, &newer, &declined] {
        state.preview(id, 5).unwrap();
    }
    assert!(state.decline_workflow(&declined, 6));
    assert_eq!(awaiting_review(&state, Some(&shown)), vec![newer, older]);
}

#[test]
fn missing_write_grants_are_named_once_in_step_order() {
    let mut state = AutomationState::default();
    let id = state.create_workflow(
        "Mixed",
        vec![
            WorkflowOperation::AddCapture {
                content: "a".into(),
            },
            task("b"),
            WorkflowOperation::AddCapture {
                content: "c".into(),
            },
        ],
        1,
    );
    assert_eq!(
        blocked_domains(&state, &id),
        vec![AgentDomain::Capture, AgentDomain::Tasks]
    );
    assert_eq!(
        grant_write_for(&blocked_domains(&state, &id)).as_deref(),
        Some("Grant Write for: Capture, Tasks.")
    );
    state
        .permissions
        .set(AgentDomain::Capture, AgentAccess::Write, true);
    state
        .permissions
        .set(AgentDomain::Tasks, AgentAccess::Write, true);
    assert_eq!(grant_write_for(&blocked_domains(&state, &id)), None);
}

#[test]
fn counts_read_like_the_page() {
    assert_eq!(job_progress(1, 2), "1 of 2 steps");
    assert_eq!(tools_and_workflows(20, 1), "20 typed tools, 1 workflow");
    assert_eq!(tools_and_workflows(20, 0), "20 typed tools, 0 workflows");
    assert_eq!(
        local_records(1),
        "1 local record in connected workflow domains"
    );
    assert_eq!(
        local_records(3),
        "3 local records in connected workflow domains"
    );
}

#[test]
fn the_notice_never_names_a_workflow_and_failures_come_first() {
    let mut state = AutomationState::default();
    assert_eq!(workflow_notice(&state, false, true, false), None);
    let failed = workflow_notice(&state, true, true, true).unwrap();
    assert!(failed.error && failed.dismiss_key.is_none());
    let pending = workflow_notice(&state, false, true, true).unwrap();
    assert_eq!(
        pending.message,
        crate::workspace_bridge::PENDING_REVIEW_NOTICE
    );
    state
        .permissions
        .set(AgentDomain::Tasks, AgentAccess::Write, true);
    let id = state.create_workflow("Private title", vec![task("secret")], 1);
    state.preview(&id, 2).unwrap();
    state.start_job(&id, 3).unwrap();
    let running = workflow_notice(&state, false, false, false).unwrap();
    assert_eq!(
        running.message,
        "Workflow ready for next step, 0 steps saved"
    );
    assert!(!running.message.contains("Private"));
    assert!(!background_running(&state));
}

#[test]
fn the_notice_counts_one_saved_step_in_the_singular() {
    let mut state = AutomationState::default();
    state
        .permissions
        .set(AgentDomain::Tasks, AgentAccess::Write, true);
    let id = state.create_workflow("Plan", vec![task("a"), task("b"), task("c")], 1);
    state.preview(&id, 2).unwrap();
    let job = state.start_job(&id, 3).unwrap();
    assert!(state.enable_background(&job));
    let message =
        |state: &AutomationState| workflow_notice(state, false, false, false).unwrap().message;
    assert_eq!(
        message(&state),
        "Background workflow running, 0 steps saved"
    );
    assert!(state.complete_step(&job, "task-1", 4));
    assert_eq!(message(&state), "Background workflow running, 1 step saved");
    assert!(state.complete_step(&job, "task-2", 5));
    assert_eq!(
        message(&state),
        "Background workflow running, 2 steps saved"
    );
}
