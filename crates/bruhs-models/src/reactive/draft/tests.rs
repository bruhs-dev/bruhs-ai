use super::*;

#[test]
fn structured_drafts_preserve_exact_operations_for_existing_review() {
    let text = r#"{"summary":"Follow up","operations":[{"type":"create_task","title":"Reply to client"},{"type":"create_knowledge_note","title":"Meeting notes","body":"Decision: review the draft"}]}"#;
    let draft = workflow_draft(&format!("```json\n{text}\n```")).unwrap();
    assert_eq!(draft.operations.len(), 2);
    assert_eq!(
        draft.operations[0],
        WorkflowOperation::CreateTask {
            title: "Reply to client".into()
        }
    );
    assert_eq!(draft.summary, "Follow up");
}

#[test]
fn invalid_extra_or_empty_operations_never_become_actionable() {
    for text in [
        r#"{"summary":"Bad","operations":[{"type":"create_task","title":""}]}"#,
        r#"{"summary":"Bad","operations":[{"type":"shell","command":"anything"}]}"#,
        r#"{"summary":"Bad","operations":[],"approved":true}"#,
        r#"{"summary":"Bad","operations":[]}"#,
        "Here is some prose and then {\"summary\":\"Bad\",\"operations\":[]}",
    ] {
        assert!(workflow_draft(text).is_none());
    }
}
