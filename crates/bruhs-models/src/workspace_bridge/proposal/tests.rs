use super::*;

#[test]
fn proposal_rejects_empty_oversized_and_invalid_late_operations() {
    let mut proposal = WorkflowProposal::single(WorkflowOperation::CreateTask {
        title: "Valid".into(),
    });
    assert!(proposal.validate().is_ok());
    proposal
        .operations
        .push(WorkflowOperation::AddCapture { content: "".into() });
    assert_eq!(proposal.validate(), Err(ProposalError::InvalidOperation));
    proposal.operations.clear();
    assert_eq!(proposal.validate(), Err(ProposalError::OperationCount));
    proposal.operations = vec![
        WorkflowOperation::CreateTask {
            title: "Valid".into()
        };
        129
    ];
    assert!(proposal.validate().is_err());
    proposal.operations.truncate(128);
    assert!(proposal.validate().is_ok());
    proposal.title = " ".into();
    assert_eq!(proposal.validate(), Err(ProposalError::Title));
    assert_eq!(
        ProposalError::Title.to_string(),
        "A workflow title of 1–4096 bytes is required."
    );
}

#[test]
fn batch_payload_has_no_approval_or_execution_field() {
    for field in ["approved", "execute", "auto_run"] {
        let mut value = serde_json::json!({"title":"Review", "operations":[{"type":"create_task","title":"Task"}]});
        value[field] = true.into();
        assert!(serde_json::from_value::<WorkflowProposal>(value).is_err());
    }
}
