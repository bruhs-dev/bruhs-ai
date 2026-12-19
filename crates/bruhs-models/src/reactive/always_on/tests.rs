use super::*;

/// Final review BC I1: a page that isn't the owner's sees an app, mail
/// or vault key card's summary but never its detail; other cards keep
/// theirs.
#[test]
fn owner_only_cards_lose_their_detail_for_other_pages() {
    use crate::crew::{ApprovalRequest, APP_REQUEST_TOOL, BRUH_SECRET_TOOL, SEND_MAIL_TOOL};
    let card = |tool: &str| OutboxItem {
        id: "o1".into(),
        agent_id: "a".into(),
        run_id: "r1".into(),
        kind: OutboxKind::Ask,
        title: "Approval needed".into(),
        message: "As you on GitHub: POST /repos/o/r/issues".into(),
        created_at: EpochMs::saturating_from_i64(1),
        read_at: None,
        resolved_at: None,
        answer: None,
        system: SystemDelivery::default(),
        approval: Some(ApprovalRequest {
            tool: tool.into(),
            summary: "As you on GitHub: POST /repos/o/r/issues".into(),
            fingerprint: "f".into(),
            state: crate::crew::ApprovalState::default(),
            detail: Some("Account: octo-work\nBody: {}".into()),
        }),
    };
    for tool in [APP_REQUEST_TOOL, SEND_MAIL_TOOL, BRUH_SECRET_TOOL] {
        let seen = card(tool).without_owner_details();
        let request = seen.approval.as_ref().unwrap();
        assert_eq!(request.detail, None, "{tool}");
        assert_eq!(request.summary, card(tool).approval.unwrap().summary);
        let signal = OutboxSignal {
            latest_unread: Some(card(tool)),
            ..OutboxSignal::default()
        }
        .without_owner_details();
        assert_eq!(signal.latest_unread, Some(seen));
    }
    assert_eq!(card("Bash").without_owner_details(), card("Bash"));
}

#[test]
fn quiet_hours_cross_midnight_and_reject_bad_times() {
    let hours = QuietHours {
        start: "22:00".into(),
        end: "07:30".into(),
        time_zone: "UTC".into(),
    };
    assert_eq!(hours.contains_minute(23 * 60), Some(true));
    assert_eq!(hours.contains_minute(7 * 60), Some(true));
    assert_eq!(hours.contains_minute(7 * 60 + 30), Some(false));
    assert_eq!(hours.contains_minute(12 * 60), Some(false));
    let day = QuietHours {
        start: "09:00".into(),
        end: "17:00".into(),
        time_zone: "UTC".into(),
    };
    assert_eq!(day.contains_minute(8 * 60 + 59), Some(false));
    assert_eq!(day.contains_minute(9 * 60), Some(true));
    let bad = QuietHours {
        start: "9:00".into(),
        ..day
    };
    assert_eq!(bad.contains_minute(0), None);
}

#[test]
fn keys_and_calendar_shapes_are_bounded() {
    assert!(valid_key("invoice-42.status"));
    assert!(!valid_key("Invoice"));
    assert!(!valid_key(""));
    assert!(!valid_key(&"a".repeat(65)));
    assert!(calendar_shape_error(&["08:00".into()], &[1, 5], "UTC").is_none());
    assert!(calendar_shape_error(&[], &[], "UTC").is_some());
    assert!(calendar_shape_error(&["24:00".into()], &[], "UTC").is_some());
    assert!(calendar_shape_error(&["08:00".into()], &[0], "UTC").is_some());
    assert_eq!(
        describe_calendar(&["08:00".into()], &[5, 4, 3, 2, 1], "Europe/Paris"),
        "Weekdays at 08:00 (Europe/Paris)"
    );
    assert_eq!(
        describe_calendar(&["18:30".into()], &[2, 4], "UTC"),
        "Tue, Thu at 18:30 (UTC)"
    );
}
