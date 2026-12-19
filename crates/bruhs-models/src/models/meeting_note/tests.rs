use super::*;
use crate::WorkflowOperation;

#[test]
fn meeting_note_keeps_exact_reviewed_text_without_capture_or_generation_fields() {
    let note = MeetingNote::new(
        "Planning 🗒".into(),
        "  Exact notes\n\nNext action: review.  ".into(),
        42,
    )
    .unwrap();
    assert_eq!(note.body, "  Exact notes\n\nNext action: review.  ");
    assert_eq!(
        serde_json::from_str::<MeetingNote>(&serde_json::to_string(&note).unwrap()).unwrap(),
        note
    );
    let fields = serde_json::to_value(&note).unwrap();
    assert_eq!(fields.as_object().unwrap().len(), 5);
    assert_eq!(note.created_at, 42);
}

#[test]
fn meeting_note_storage_rejects_corrupt_content_and_identity() {
    let original =
        serde_json::to_value(MeetingNote::new("Title".into(), "Body".into(), 42).unwrap()).unwrap();
    for (field, value) in [
        ("id", serde_json::json!("")),
        ("title", serde_json::json!(" ")),
        ("body", serde_json::json!("x".repeat(65537))),
        ("updated_at", serde_json::json!(41)),
        ("unknown", serde_json::json!(true)),
    ] {
        let mut invalid = original.clone();
        invalid[field] = value;
        assert!(
            serde_json::from_value::<MeetingNote>(invalid).is_err(),
            "{field}"
        );
    }
}

#[test]
fn meeting_note_content_bounds_and_legacy_empty_body_are_explicit() {
    assert!(MeetingNote::new("Title".into(), String::new(), 1).is_ok());
    assert!(MeetingNote::new(" ".into(), "Body".into(), 1).is_err());
    assert!(MeetingNote::new("T".repeat(4097), String::new(), 1).is_err());
    assert!(MeetingNote::new("Title".into(), "B".repeat(65537), 1).is_err());
    let operation: WorkflowOperation =
        serde_json::from_str(r#"{"type":"create_meeting_note","title":"Legacy title"}"#).unwrap();
    assert!(operation.is_valid());
    assert_eq!(
        operation.review_fields(|_| String::new()),
        vec![("Title", "Legacy title".into()), ("Body", String::new())]
    );
}

#[test]
fn exact_note_lookup_refuses_missing_and_duplicate_identities() {
    let first = MeetingNote::new("First".into(), "Original".into(), 1).unwrap();
    let mut duplicate = first.clone();
    duplicate.body = "Different original".into();
    assert!(MeetingNote::find_unique(&[first.clone(), duplicate], &first.id).is_err());
    assert!(MeetingNote::find_unique(std::slice::from_ref(&first), "missing").is_err());
    assert_eq!(
        MeetingNote::find_unique(std::slice::from_ref(&first), &first.id).unwrap(),
        &first
    );
}

#[test]
fn local_note_search_keeps_full_text_and_has_a_distinct_record_kind_and_route() {
    let note = MeetingNote::new(
        "Meeting title".into(),
        "  Unique body 🗒\n\nSecond line  ".into(),
        9,
    )
    .unwrap();
    let projection = crate::SearchDocument::from(&note);
    assert_eq!(projection.kind, crate::SearchKind::MeetingNote);
    assert_eq!(projection.kind.label(), "Meeting note");
    assert_eq!(projection.body, note.body);
    assert_eq!(projection.updated_at_ms, 9);
    assert_eq!(
        crate::SearchIndex::new([projection]).search("unique 🗒", 1)[0]
            .document
            .id,
        note.id
    );
    let route = crate::AppView::MeetingNoteDetail { note_id: note.id };
    assert_eq!(route.as_str(), "meeting_note_detail");
    assert_eq!(
        serde_json::from_str::<crate::AppView>(&serde_json::to_string(&route).unwrap()).unwrap(),
        route
    );
}
