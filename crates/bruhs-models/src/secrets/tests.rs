use super::*;

#[test]
fn reviewed_text_keeps_every_line_break_visible() {
    assert_eq!(
        review_text("a\u{2028}b\u{2029}c\u{85}d\ne"),
        "a\\u{2028}b\\u{2029}c\\u{85}d\\ne"
    );
    assert_eq!(review_text("Lunch at 12 ☕"), "Lunch at 12 ☕");
}

fn request(saved_available: bool, saved_source: Option<SavedSource>) -> SecretRequest {
    SecretRequest {
        id: "request".into(),
        thread_id: ThreadId::new_v4(),
        operation: SecretOperation {
            name: "DEPLOY_KEY".into(),
            reason: "Deploy".into(),
            env_var: "DEPLOY_KEY".into(),
            command: vec!["deploy".into()],
        },
        cwd: "/tmp/x".into(),
        saved_available,
        storage_unavailable: false,
        connection: None,
        saved_source,
    }
}

#[test]
fn the_saved_source_reads_plainly_and_forget_is_project_only() {
    assert_eq!(
        saved_source_label(SavedSource::Project),
        "Saved for this project"
    );
    assert_eq!(
        saved_source_label(SavedSource::Global),
        "Saved for all projects"
    );
    assert_eq!(
        saved_source_label(SavedSource::OnePassword),
        "From 1Password"
    );
    // The footer speaks for Save securely, not for a shared source.
    assert!(SECRET_FORM_FOOTER.starts_with("Save securely"));
    assert!(forget_offered(&request(true, Some(SavedSource::Project))));
    assert!(forget_offered(&request(true, None)));
    assert!(!forget_offered(&request(true, Some(SavedSource::Global))));
    assert!(!forget_offered(&request(
        true,
        Some(SavedSource::OnePassword)
    )));
    assert!(!forget_offered(&request(false, None)));
    assert!(!forget_offered(&request(false, Some(SavedSource::Project))));
}

#[test]
fn a_request_without_a_source_keeps_the_old_wire() {
    let old = request(false, None);
    let wire = serde_json::to_value(&old).unwrap();
    assert!(wire.get("saved_source").is_none());
    let read: SecretRequest = serde_json::from_value(wire).unwrap();
    assert_eq!(read, old);
    let shared = request(true, Some(SavedSource::OnePassword));
    let wire = serde_json::to_value(&shared).unwrap();
    assert_eq!(wire["saved_source"], "one_password");
    assert_eq!(
        serde_json::from_value::<SecretRequest>(wire).unwrap(),
        shared
    );
}

#[test]
fn operation_review_cannot_be_reordered_by_unicode_format_controls() {
    let operation = SecretOperation {
        name: "Key".into(),
        reason: "Deploy".into(),
        env_var: "API_KEY".into(),
        command: vec!["safe\u{202e}destructive".into()],
    };
    assert!(operation.validate().is_err());
    assert_eq!(
        review_text("/tmp/\u{202e}hidden\n"),
        "/tmp/\\u{202e}hidden\\n"
    );
    assert_eq!(review_text("/tmp/日本語"), "/tmp/日本語");
}

#[test]
fn credential_requests_reject_missing_operations_and_process_control_variables() {
    let mut operation = SecretOperation {
        name: "Service key".into(),
        reason: "Deploy this project".into(),
        env_var: "SERVICE_API_KEY".into(),
        command: vec!["deploy".into()],
    };
    assert!(operation.validate().is_ok());
    operation.command.clear();
    assert!(operation.validate().is_err());
    operation.command.push("deploy".into());
    for name in [
        "PATH",
        "HOME",
        "BASH_ENV",
        "DYLD_INSERT_LIBRARIES",
        "LD_PRELOAD",
        "invalid=name",
    ] {
        operation.env_var = name.into();
        assert!(operation.validate().is_err(), "{name}");
    }
}
