use super::*;

#[test]
fn report_is_split_from_the_body_and_bounded() {
    let text = "Found two invoices.\n\n```bruhs-report\n{\"outcome\":\"notify\",\"title\":\"Two invoices due\",\"message\":\"ACME 42 EUR due Friday.\",\"remember\":[{\"key\":\"acme-vendor\",\"kind\":\"note\",\"text\":\"ACME bills monthly\"},{\"key\":\"BAD KEY\",\"text\":\"x\"}],\"follow_ups\":[{\"key\":\"acme-due\",\"in_minutes\":60,\"note\":\"Check payment\"},{\"key\":\"both\",\"in_minutes\":1,\"at\":\"2026-01-01T00:00:00Z\",\"note\":\"x\"}]}\n```\n";
    let parsed = parse_answer(text);
    assert_eq!(parsed.body, "Found two invoices.");
    let report = parsed.report.unwrap();
    assert_eq!(report.outcome, RunOutcome::Notify);
    assert_eq!(report.remember.len(), 1);
    assert_eq!(report.follow_ups.len(), 1);
    assert_eq!(parsed.warnings.len(), 2);
    assert_eq!(
        effective_outcome(&parsed.body, Some(&report)).0,
        RunOutcome::Notify
    );
}

#[test]
fn missing_or_malformed_reports_stay_quiet_but_drafts_still_ask() {
    let plain = parse_answer("Nothing new.");
    assert!(plain.report.is_none() && plain.warnings.is_empty());
    assert_eq!(effective_outcome(&plain.body, None).0, RunOutcome::Silent);

    let broken = parse_answer("Body\n```bruhs-report\n{not json}\n```");
    assert_eq!(broken.body, "Body");
    assert!(broken.report.is_none());
    assert_eq!(broken.warnings.len(), 1);

    let unclosed = parse_answer("Body\n```bruhs-report\n{\"outcome\":\"ask\"");
    assert_eq!(unclosed.body, "Body");
    assert!(unclosed.report.is_none());

    let draft = r#"{"summary":"Follow up","operations":[{"type":"create_task","title":"Reply"}]}"#;
    let parsed = parse_answer(&format!(
        "{draft}\n```bruhs-report\n{{\"outcome\":\"silent\"}}\n```"
    ));
    assert_eq!(parsed.body, draft);
    let (outcome, title, message) = effective_outcome(&parsed.body, parsed.report.as_ref());
    assert_eq!(outcome, RunOutcome::Ask);
    assert_eq!(title, "Review proposed changes");
    assert_eq!(message, "Follow up");
}

#[test]
fn empty_updates_are_silenced_and_unknown_fields_rejected() {
    let parsed = parse_answer("x\n```bruhs-report\n{\"outcome\":\"notify\"}\n```");
    assert_eq!(parsed.report.unwrap().outcome, RunOutcome::Silent);
    let parsed = parse_answer("x\n```bruhs-report\n{\"outcome\":\"notify\",\"approve\":true}\n```");
    assert!(parsed.report.is_none());
}
