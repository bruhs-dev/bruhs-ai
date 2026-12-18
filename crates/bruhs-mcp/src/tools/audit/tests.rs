use super::*;
use bruhs_models::{AgentAccess, AgentDomain, WorkflowOperation};

#[test]
fn streamed_rows_preserve_the_complete_pretty_json_bytes() {
    let mut state = AutomationState::default();
    for allowed in [false, true] {
        state
            .permissions
            .set(AgentDomain::Knowledge, AgentAccess::Write, allowed);
        let id = state.create_workflow(
            "Audit ΟΣ Café 👩🏽‍💻",
            vec![WorkflowOperation::CreateKnowledgeNote {
                title: "A \"quoted\" title".into(),
                body: "line one\n\\ literal \"created_at_ms\": 7\tkept".repeat(64),
            }],
            123,
        );
        state.preview(&id, 456).expect("valid preview");
        let expected = serde_json::to_string_pretty(&json!({
            "permissions":state.permissions,"workflows":state.workflows,
            "jobs":state.jobs,"audit":state.audit,
        }))
        .expect("reference audit");
        assert_eq!(
            encode(&state, Vec::new()).expect("streamed audit"),
            expected
        );
    }
    assert_eq!(
        encode(&AutomationState::default(), Vec::new()).expect("empty audit"),
        serde_json::to_string_pretty(&json!({
            "permissions":AutomationState::default().permissions,
            "workflows":[],"jobs":[],"audit":[],
        }))
        .expect("empty reference"),
    );
}

#[test]
fn reused_storage_encodes_current_state_without_old_response_bytes() {
    let mut state = AutomationState::default();
    let id = state.create_workflow(
        "Long prior response",
        vec![
            WorkflowOperation::CreateKnowledgeNote {
                title: "Old title".into(),
                body: "old private text ΟΣ Café 👩🏽‍💻".repeat(1024),
            };
            32
        ],
        1,
    );
    state.preview(&id, 2).unwrap();
    let prior = encode(&state, Vec::new()).unwrap();
    let allocation = prior.as_ptr();
    let capacity = prior.capacity();
    let state = AutomationState::default();
    let text = encode(&state, prior.into_bytes()).unwrap();
    assert_eq!(text.as_ptr(), allocation);
    assert_eq!(text.capacity(), capacity);
    assert_eq!(text, encode(&state, Vec::new()).unwrap());
    assert!(!text.contains("old private text"));
}
