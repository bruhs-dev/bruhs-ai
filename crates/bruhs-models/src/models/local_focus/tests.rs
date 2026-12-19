use super::*;

#[test]
fn rejects_content_fields_and_malformed_metadata() {
    let mut sample = LocalFocusObservation {
        id: "observation".into(),
        meeting_id: "meeting".into(),
        observed_at_ms: 1,
        focus: LocalFocus::Available {
            app_name: "Chrome".into(),
            bundle_id: None,
        },
    };
    assert!(sample.is_valid());
    assert_eq!(sample.label(), "Local focus: Chrome");
    sample.observed_at_ms = 0;
    assert!(!sample.is_valid());
    assert!(serde_json::from_str::<LocalFocus>(
        r#"{"availability":"available","app_name":"Chrome","bundle_id":null,"url":"private"}"#
    )
    .is_err());
    assert!(serde_json::from_str::<LocalFocus>(
        r#"{"availability":"unavailable","app_name":"Chrome"}"#
    )
    .is_err());
}
