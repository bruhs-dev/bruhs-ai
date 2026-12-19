use super::*;
#[test]
fn references_cannot_redirect_a_saved_credential() {
    let config = validated_config(TrackerConfig {
        provider: TrackerProvider::Linear,
        origin: "https://api.linear.app".into(),
        email: String::new(),
        oauth: false,
    })
    .unwrap();
    for reference in [
        "https://other.test/issue/ENG-42",
        "https://owner:secret@linear.app/issue/ENG-42",
        "ENG-42/../../",
        "ENG-0",
    ] {
        assert!(issue_reference(&config, reference).is_err(), "{reference}");
    }
    assert_eq!(
        issue_reference(&config, "https://linear.app/team/issue/ENG-42/hello").unwrap(),
        "ENG-42"
    );
    assert!(issue_reference(&config, "https://linear.app.evil/issue/ENG-42").is_err());
}
#[test]
fn retired_tracker_settings_cannot_be_used_or_hide_linear() {
    let old = r#"[
            {"provider":"jira","origin":"https://example.test","email":"a@example.test"},
            {"provider":"linear","origin":"https://api.linear.app","email":""}
        ]"#;
    let configs: Vec<TrackerConfig> = serde_json::from_str(old).unwrap();
    assert!(validated_config(configs[0].clone()).is_err());
    let mut configs = tracker_configs_from_bytes(old.as_bytes()).unwrap();
    assert_eq!(configs.len(), 1);
    assert!(validated_config(configs.remove(0)).is_ok());
    assert!(tracker_configs_from_bytes(b"invalid").is_err());
}
