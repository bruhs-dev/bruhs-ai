use super::*;
use crate::ids::ThreadId;
use crate::reactive::RunReport;
use crate::EpochMs;

fn run() -> ReactiveRun {
    ReactiveRun {
        id: "run-1".into(),
        agent_id: "agent".into(),
        source_id: None,
        subscription_id: None,
        event_id: None,
        status: RunStatus::Completed,
        prompt: String::new(),
        thread_id: ThreadId::new_v4(),
        session_id: None,
        created_at: EpochMs::UNIX_EPOCH,
        updated_at: EpochMs::UNIX_EPOCH,
        not_before: EpochMs::UNIX_EPOCH,
        result: None,
        error: None,
        trigger: None,
        task_checkout: Default::default(),
        merged_runs: Vec::new(),
        merged_into: None,
        report: None,
        report_warning: None,
        fresh_session: false,
        context_tokens: None,
        owner_message: None,
    }
}

#[test]
fn run_cards_explain_triggers_batches_sessions_and_report_outcomes() {
    let mut quiet = run();
    assert_eq!(trigger_label(&quiet), "Event");
    assert_eq!(outcome_badge(&quiet), None);
    assert!(run_notes(&quiet).is_empty());
    assert!(run_notes_with_tone(&quiet).is_empty());
    quiet.report = Some(RunReport::default());
    assert_eq!(outcome_badge(&quiet), None);

    let mut merged = run();
    merged.status = RunStatus::Merged;
    merged.merged_into = Some("abcdef0123456789".into());
    merged.trigger = Some(RunTrigger::FollowUp {
        follow_up_id: "f".into(),
    });
    assert_eq!(run_label(merged.status), "Handled with another run");
    assert_eq!(trigger_label(&merged), "Follow-up");
    assert_eq!(
        run_notes(&merged),
        vec!["Handled with run abcdef01".to_string()]
    );

    merged.error = Some("Handled together with an earlier queued item.".into());
    assert_eq!(run_error(&merged), None);
    assert_eq!(
        run_notes_with_tone(&merged).last(),
        Some(&(
            "Handled together with an earlier queued item.".to_string(),
            RunNoteTone::Muted
        ))
    );

    let mut failed = run();
    failed.status = RunStatus::Failed;
    failed.error = Some("The provider exited.".into());
    assert_eq!(run_error(&failed), Some("The provider exited."));
    assert!(run_notes(&failed).is_empty());

    let mut batch = run();
    batch.merged_runs = vec!["a".into()];
    assert_eq!(
        run_notes(&batch),
        vec!["Handled 1 more item in this run".to_string()]
    );
    batch.merged_runs = vec!["a".into(), "b".into()];
    batch.fresh_session = true;
    batch.report_warning = Some("A follow-up key was invalid.".into());
    batch.report = Some(RunReport {
        outcome: RunOutcome::Ask,
        ..RunReport::default()
    });
    assert_eq!(outcome_badge(&batch), Some("Asked"));
    assert_eq!(
        report_warning(&batch).as_deref(),
        Some("Report note: A follow-up key was invalid.")
    );
    assert_eq!(
        run_notes_with_tone(&batch),
        vec![
            (
                "Handled 2 more items in this run".to_string(),
                RunNoteTone::Muted
            ),
            (
                "Started a new conversation; memory carried over.".to_string(),
                RunNoteTone::Muted
            ),
            (
                "Report note: A follow-up key was invalid.".to_string(),
                RunNoteTone::Warning
            ),
        ]
    );
    assert_eq!(short_run_id("short"), "short");
}

#[test]
fn interval_formatting_and_parsing_cover_boundaries() {
    assert_eq!(format_interval_seconds(5_000), "5");
    assert_eq!(format_interval_seconds(1_250), "1.250");
    assert_eq!(parse_interval_millis("5", false).unwrap(), 5_000);
    assert_eq!(parse_interval_millis("1.25", false).unwrap(), 1_250);
    assert_eq!(parse_interval_millis("0", true).unwrap(), 0);
    assert!(parse_interval_millis("0", false).is_err());
    assert!(parse_interval_millis("1.2345", true).is_err());
    assert!(parse_interval_millis("abc", true).is_err());
    assert!(parse_interval_millis("999999999999999999", true).is_err());
}

#[test]
fn run_and_source_labels_cover_all_variants() {
    for status in [
        RunStatus::AwaitingReview,
        RunStatus::Queued,
        RunStatus::Running,
        RunStatus::Completed,
        RunStatus::Failed,
        RunStatus::Interrupted,
        RunStatus::Cancelled,
        RunStatus::Merged,
    ] {
        assert!(!run_label(status).is_empty());
    }
    assert_eq!(source_label(&SourceKind::Webhook), "Webhook");
    assert_eq!(source_label(&SourceKind::Custom), "Custom event");
    assert_eq!(source_label(&SourceKind::Other), SOURCE_KIND_OTHER);
}
