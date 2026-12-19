use super::*;

fn segment(id: &str) -> TranscriptSegment {
    TranscriptSegment {
        id: id.into(),
        meeting_id: "m".into(),
        speaker_id: None,
        start_ms: 0,
        end_ms: 1,
        text: "Saved ΟΣ".into(),
        confidence: 0.9,
        partial: false,
        speaker_confidence: None,
    }
}

#[test]
fn mutable_access_invalidates_valid_and_invalid_results_beyond_the_page() {
    let mut map: TranscriptMap = [(
        "m".into(),
        (0..123).map(|i| segment(&format!("s{i}"))).collect(),
    )]
    .into_iter()
    .collect();
    assert_eq!(map.validate("m"), Ok(()));
    assert_eq!(map.validate("m"), Ok(()));
    assert!(map.validation.lock().expect("validation").is_some());
    map.get_mut("m").expect("transcript")[122].id = "s0".into();
    assert!(map.validation.lock().expect("validation").is_none());
    assert_eq!(
        map.validate("m"),
        Err(TranscriptValidationError::InvalidSegments)
    );
    for (_, rows) in &mut map {
        rows[122].id = "fixed".into();
    }
    assert!(map.validation.lock().expect("validation").is_none());
    assert_eq!(map.validate("m"), Ok(()));
    map.entry("m".into()).or_default()[122].confidence = f32::NAN;
    assert_eq!(
        map.validate("m"),
        Err(TranscriptValidationError::InvalidSegments)
    );
}

#[test]
fn identity_changes_replacements_and_serialization_never_reuse_a_foreign_result() {
    let mut map: TranscriptMap = [("m".into(), vec![segment("s")])].into_iter().collect();
    assert_eq!(map.validate("m"), Ok(()));
    let rows = map.remove("m").expect("transcript");
    map.insert("foreign".into(), rows);
    assert_eq!(
        map.validate("foreign"),
        Err(TranscriptValidationError::InvalidSegments)
    );
    let mut cloned = map.clone();
    assert!(cloned.validation.lock().expect("validation").is_none());
    cloned.get_mut("foreign").expect("transcript")[0].meeting_id = "foreign".into();
    assert_eq!(cloned.validate("foreign"), Ok(()));
    let json = serde_json::to_string(&cloned).expect("serialize");
    assert_eq!(
        json,
        serde_json::to_string(&cloned.records).expect("plain records")
    );
    let restored: TranscriptMap = serde_json::from_str(&json).expect("restore");
    assert!(restored.validation.lock().expect("validation").is_none());
    assert_eq!(restored.validate("foreign"), Ok(()));
    assert_eq!(
        map.validate("foreign"),
        Err(TranscriptValidationError::InvalidSegments)
    );
}

#[test]
fn validation_results_remain_bound_to_the_requested_meeting() {
    let map: TranscriptMap = [
        ("m".into(), vec![segment("s")]),
        ("other".into(), vec![segment("foreign")]),
    ]
    .into_iter()
    .collect();
    assert_eq!(map.validate("m"), Ok(()));
    assert_eq!(
        map.validate("other"),
        Err(TranscriptValidationError::InvalidSegments)
    );
    assert_eq!(map.validate("m"), Ok(()));
    assert_eq!(
        map.validation
            .lock()
            .expect("validation")
            .as_ref()
            .expect("cached result")
            .0,
        "m"
    );
}
