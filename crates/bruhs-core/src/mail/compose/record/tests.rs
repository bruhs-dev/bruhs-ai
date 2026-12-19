use super::*;
use crate::mail::MailboxId;
use bruhs_models::connections::ServiceProvider;

fn reference() -> MailDraftRef {
    MailboxId::from_broker_identity(ServiceProvider::Gmail, &"a".repeat(64), "subject")
        .unwrap()
        .draft("editable", None)
        .unwrap()
}

fn prepared() -> PreparedReference {
    PreparedReference {
        id: "b".repeat(64),
        source_revision: 1,
        connection_id: "connection".into(),
        sha256: "c".repeat(64),
    }
}

#[test]
fn incomplete_recipients_survive_restart_and_repeated_save_preserves_review() {
    let content = MailComposeContent {
        to: "Unfinished <someone@".into(),
        subject: "Unfinished subject".into(),
        ..Default::default()
    };
    let mut record = DraftPayload::new(content.clone(), None, EpochMs::new(10).unwrap()).unwrap();
    record.prepared = Some(prepared());
    let mut reopened = DraftPayload::decode(&record.encode().unwrap(), &reference()).unwrap();
    assert!(!reopened
        .edit(content.clone(), EpochMs::new(30).unwrap())
        .unwrap());
    assert_eq!(reopened.updated_at_ms, 10);
    assert!(reopened.prepared.is_some());
    assert_eq!(reopened.content, content);
    assert!(reopened.content.validate_send().is_err());
}

#[test]
fn any_actual_edit_invalidates_preparation_and_clock_regression_keeps_update_time() {
    let mut record =
        DraftPayload::new(Default::default(), None, EpochMs::new(20).unwrap()).unwrap();
    record.prepared = Some(prepared());
    let content = MailComposeContent {
        body: "new content".into(),
        ..Default::default()
    };
    assert!(record.edit(content, EpochMs::new(10).unwrap()).unwrap());
    assert!(record.prepared.is_none());
    assert_eq!(record.updated_at_ms, 20);
}

#[test]
fn unsupported_corrupt_or_foreign_reply_payloads_are_retained_as_errors() {
    let record = DraftPayload::new(Default::default(), None, EpochMs::new(20).unwrap()).unwrap();
    let mut value = serde_json::to_value(record).unwrap();
    for (field, invalid) in [
        ("version", serde_json::json!(2)),
        ("updated_at_ms", serde_json::json!(1)),
        (
            "prepared",
            serde_json::json!({"id":"bad","source_revision":1,"connection_id":"connection","sha256":"bad"}),
        ),
        (
            "reply",
            serde_json::json!({"external_thread_id":"another-thread","message_id":"message"}),
        ),
    ] {
        let original = value[field].clone();
        value[field] = invalid;
        assert!(matches!(
            DraftPayload::decode(&value.to_string(), &reference()),
            Err(ComposeError::InvalidDraft)
        ));
        value[field] = original;
    }
}
