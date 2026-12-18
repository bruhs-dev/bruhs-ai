use super::*;

#[test]
fn terminal_and_pending_states_roundtrip_without_accepting_extra_fields() {
    for state in [
        SummaryGenerationState::Pending,
        SummaryGenerationState::Failed,
        SummaryGenerationState::Cancelled,
    ] {
        let mut encoded = serde_json::to_value(&state).unwrap();
        assert_eq!(
            serde_json::from_value::<SummaryGenerationState>(encoded.clone()).unwrap(),
            state
        );
        encoded["unexpected"] = true.into();
        assert!(serde_json::from_value::<SummaryGenerationState>(encoded).is_err());
    }
}

#[test]
fn successful_receipt_requires_its_summary_and_known_fields() {
    for encoded in [
        serde_json::json!({"status":"succeeded"}),
        serde_json::json!({"status":"unknown"}),
        serde_json::json!({"status":"pending", "summary":null}),
    ] {
        assert!(serde_json::from_value::<SummaryGenerationState>(encoded).is_err());
    }
}
