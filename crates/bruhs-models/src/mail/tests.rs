use super::attachment_file_name;
#[test]
fn attachment_names_remain_unicode_basenames_without_paths_or_control_bytes() {
    for (input, expected) in [
        ("../../設計.pdf", "設計.pdf"),
        ("C:\\mail\\café.txt", "café.txt"),
        ("folder/name\r\n\0.txt", "name.txt"),
        ("", "attachment"),
        ("..", "attachment"),
        ("folder/", "attachment"),
    ] {
        assert_eq!(attachment_file_name(input), expected);
    }
}

#[test]
fn schedule_states_use_snake_case_and_updates_reject_unknown_fields() {
    use super::{MailCheckState, MailScanState, MailSyncScheduleUpdate};
    assert_eq!(
        serde_json::to_value(MailScanState::NotStarted).unwrap(),
        "not_started"
    );
    assert_eq!(
        serde_json::to_value(MailCheckState::ManualOnly).unwrap(),
        "manual_only"
    );
    assert!(
        !serde_json::from_str::<MailSyncScheduleUpdate>(r#"{"automatic":false}"#)
            .unwrap()
            .automatic
    );
    assert!(
        serde_json::from_str::<MailSyncScheduleUpdate>(r#"{"automatic":true,"interval":5}"#)
            .is_err()
    );
}
