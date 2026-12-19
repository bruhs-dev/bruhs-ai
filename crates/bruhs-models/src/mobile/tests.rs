use super::*;
#[test]
fn mobile_project_offer_preserves_legacy_wire_format_and_marks_limited_hosts() {
    let original = serde_json::json!({
        "id": Uuid::new_v4(),
        "name": "Example",
        "current": true,
        "branch": null,
    });
    let mut project: MobileProject = serde_json::from_value(original.clone()).unwrap();
    assert!(!project.existing_only);
    assert_eq!(serde_json::to_value(&project).unwrap(), original);
    project.existing_only = true;
    let offered = serde_json::to_value(&project).unwrap();
    assert_eq!(offered["existing_only"], true);
    assert_eq!(
        serde_json::from_value::<MobileProject>(offered).unwrap(),
        project
    );
}

#[test]
fn mobile_project_selection_is_exclusive_and_legacy_targets_round_trip() {
    let mut target: MobileLinkTarget = serde_json::from_str(r#"{"provider":"codex"}"#).unwrap();
    assert!(serde_json::to_value(&target)
        .unwrap()
        .get("project_id")
        .is_none());
    target.project_id = Some(Uuid::new_v4());
    assert!(target.destination().is_ok());
    target.repository = Some("owner/repo".into());
    assert!(matches!(
        target.destination(),
        Err(PromptLinkError::DuplicateTarget)
    ));
    target.repository = None;
    target.provider = None;
    target.pull_request = Some("owner/repo#4".into());
    assert!(matches!(
        target.destination(),
        Err(PromptLinkError::DuplicateTarget)
    ));
}

#[test]
fn mobile_text_pages_preserve_utf8_and_bad_offsets_are_actionable() {
    let text = "A🦀東京Z";
    let mut offset = 0;
    let mut restored = String::new();
    loop {
        let (part, next) = text_slice(text, offset, 4).unwrap();
        restored.push_str(part);
        if let Some(next) = next {
            offset = next;
        } else {
            break;
        }
    }
    assert_eq!(restored, text);
    assert!(text_slice(text, 2, 4).is_err());
    let (offset, tail) = text_tail(text, 5);
    assert_eq!(&text[offset..], tail);
    assert!(tail.len() <= 5);
}
