use super::*;

fn summary() -> MeetingSummary {
    MeetingSummary {
        tldr: "Done".into(),
        action_items: vec![],
        decisions: vec![],
        topics: vec![],
        generated_by: "fixture".into(),
        generated_at: 1,
    }
}

#[test]
fn receipts_replay_only_for_the_same_options() {
    let request = SummaryGenerationRequest::new("m".into(), true, false);
    let receipt = |state| SummaryGenerationReceipt {
        request: request.clone(),
        state,
    };
    assert_eq!(
        receipt_result(
            receipt(SummaryGenerationState::Succeeded { summary: summary() }),
            &request
        )
        .unwrap(),
        summary()
    );
    let mut other = request.clone();
    other.replace_observations = true;
    assert!(matches!(
        receipt_result(receipt(SummaryGenerationState::Pending), &other),
        Err(SummaryGenerationError::IdentityReused)
    ));
    assert!(matches!(
        receipt_result(receipt(SummaryGenerationState::Pending), &request),
        Err(SummaryGenerationError::Unresolved)
    ));
    assert!(matches!(
        receipt_result(receipt(SummaryGenerationState::Cancelled), &request),
        Err(SummaryGenerationError::Ended)
    ));
}

/// The provider's error stays attached as the source instead of being
/// reduced to a generic message.
#[tokio::test]
async fn a_provider_failure_keeps_its_cause_and_settles_the_receipt() {
    use crate::meetings::{InMemoryMeetingStore, MeetingRecords, SummaryGenerationStore};
    let store = InMemoryMeetingStore::new();
    let meeting = store
        .create_meeting(Meeting::new("Fixture", 0.0))
        .await
        .unwrap();
    let segment = TranscriptSegment {
        id: "s".into(),
        meeting_id: meeting.id.clone(),
        speaker_id: None,
        start_ms: 0,
        end_ms: 1,
        text: "Final".into(),
        confidence: 1.0,
        partial: false,
        speaker_confidence: None,
    };
    let request = SummaryGenerationRequest::new(meeting.id.clone(), false, false);
    let error = generate_and_commit(
        &store,
        meeting,
        vec![segment],
        request.clone(),
        |_, _, _| async { Err(SummarizeError::Provider("rate limited".into())) },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, SummaryGenerationError::Generation(_)));
    assert_eq!(
        std::error::Error::source(&error).map(ToString::to_string),
        Some(SummarizeError::Provider("rate limited".into()).to_string())
    );
    let receipt = store
        .summary_generation(&request.meeting_id, &request.request_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receipt.state, SummaryGenerationState::Failed);
}
