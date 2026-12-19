use super::{apply_draft_outcome_acks, draft_outcome_commands, AutomationState};
use bruhs_models::{
    reactive::{DraftOutcomeKind, ReactiveCommand},
    WorkflowOperation, WorkflowStatus,
};

#[test]
fn settled_draft_workflows_report_once_per_status_and_plain_workflows_never_do() {
    let mut state = AutomationState::default();
    let operations = vec![WorkflowOperation::CreateTask {
        title: "Review the quote".into(),
    }];
    let draft = state.create_reactive_workflow("Draft", operations.clone(), "run-7", 1);
    let plain = state.create_workflow("Plain", operations, 1);
    assert!(
        draft_outcome_commands(&state).is_empty(),
        "nothing settled yet"
    );
    for workflow in &mut state.workflows {
        workflow.status = WorkflowStatus::Declined;
    }
    let commands = draft_outcome_commands(&state);
    assert_eq!(commands.len(), 1, "only the draft-made workflow reports");
    let (workflow_id, status, command) = &commands[0];
    assert_eq!(workflow_id, &draft);
    assert_ne!(workflow_id, &plain);
    assert_eq!(*status, WorkflowStatus::Declined);
    assert_eq!(
        command,
        &ReactiveCommand::DraftOutcome {
            run_id: "run-7".into(),
            workflow_id: draft.clone(),
            outcome: DraftOutcomeKind::Declined,
            applied_steps: 0,
            total_steps: 1,
        }
    );
    assert!(apply_draft_outcome_acks(
        &mut state,
        &[(draft.clone(), WorkflowStatus::Declined)]
    ));
    assert!(draft_outcome_commands(&state).is_empty(), "acknowledged");
    assert!(!apply_draft_outcome_acks(
        &mut state,
        &[(draft, WorkflowStatus::Declined)]
    ));
}
