use super::{
    desktop_task_completion_mark, desktop_task_success_like_web, relative_time_from,
    tasks_panel_snapshot_like_web, tasks_panel_timestamp_like_web, EpochMs,
    TASKS_PANEL_BODY_FONT_FAMILY, TASKS_PANEL_DISMISS_TOOLTIP, TASKS_PANEL_EMPTY_LABEL,
    TASKS_PANEL_LABEL_FONT_FAMILY, TASKS_PANEL_LOG_FONT_FAMILY, TASKS_PANEL_LOG_MAX_HEIGHT_PX,
    TASKS_PANEL_LOG_TEXT_SIZE_PX, TASKS_PANEL_RADIUS_PX, TASKS_PANEL_RECENT_EMPTY_LOG,
    TASKS_PANEL_RECENT_LABEL, TASKS_PANEL_ROW_LABEL_TEXT_SIZE_PX, TASKS_PANEL_RUNNING_DOT_GAP_PX,
    TASKS_PANEL_RUNNING_DOT_SIZE_PX, TASKS_PANEL_RUNNING_EMPTY_LOG, TASKS_PANEL_RUNNING_LABEL,
    TASKS_PANEL_SECTION_TEXT_SIZE_PX, TASKS_PANEL_STATUS_TEXT_SIZE_PX,
    TASKS_PANEL_TIME_TEXT_SIZE_PX,
};
use bruhs_core::{BackgroundTask, TaskKind, TaskStatus};

fn task(id: &str, started_at: i64, ended_at: Option<i64>) -> BackgroundTask {
    BackgroundTask {
        id: id.to_string(),
        thread_id: "thread".to_string(),
        parent_task_id: None,
        kind: TaskKind::Shell,
        label: id.to_string(),
        status: if ended_at.is_some() {
            TaskStatus::Exited
        } else {
            TaskStatus::Running
        },
        started_at,
        ended_at,
        exit_code: ended_at.map(|_| 0),
        meta: serde_json::Value::Null,
        log_tail: String::new(),
    }
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_completion_marks_should_match_web_panel() {
    assert_eq!(desktop_task_completion_mark(true), "✓");
    assert_eq!(desktop_task_completion_mark(false), "✗");
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_success_condition_should_match_web_panel() {
    assert!(desktop_task_success_like_web(&TaskStatus::Exited, Some(0)));
    assert!(desktop_task_success_like_web(&TaskStatus::Exited, None));
    assert!(!desktop_task_success_like_web(&TaskStatus::Exited, Some(1)));
    assert!(!desktop_task_success_like_web(&TaskStatus::Killed, None));
    assert!(!desktop_task_success_like_web(&TaskStatus::Failed, Some(0)));
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_snapshot_order_should_match_web_stream_reference() {
    let tasks = tasks_panel_snapshot_like_web(vec![
        task("older-finished", 100, Some(200)),
        task("newer-running", 300, None),
        task("newer-finished", 100, Some(400)),
    ]);

    assert_eq!(
        tasks
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>(),
        vec!["older-finished", "newer-running", "newer-finished"]
    );
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_timestamps_should_match_web_running_and_recent_rows() {
    let now = EpochMs::new(300_000).unwrap();
    let mut recent_without_end = task("failed-without-end", 60_000, None);
    recent_without_end.status = TaskStatus::Failed;

    assert_eq!(
        tasks_panel_timestamp_like_web(&task("running", 240_000, None), now),
        "1m"
    );
    assert_eq!(
        tasks_panel_timestamp_like_web(&task("finished", 60_000, Some(180_000)), now),
        "2m"
    );
    assert_eq!(tasks_panel_timestamp_like_web(&recent_without_end, now), "");
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_copy_should_match_web_panel() {
    assert_eq!(TASKS_PANEL_EMPTY_LABEL, "No background tasks");
    assert_eq!(TASKS_PANEL_RUNNING_LABEL, "Running");
    assert_eq!(TASKS_PANEL_RECENT_LABEL, "Recent");
    assert_eq!(TASKS_PANEL_RUNNING_EMPTY_LOG, "No output yet...");
    assert_eq!(TASKS_PANEL_RECENT_EMPTY_LOG, "No output.");
    assert_eq!(TASKS_PANEL_DISMISS_TOOLTIP, "Dismiss");
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_typography_should_match_web_panel() {
    assert_eq!(TASKS_PANEL_BODY_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASKS_PANEL_LABEL_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(TASKS_PANEL_LOG_FONT_FAMILY, "Monaspace Neon");
    assert_eq!(TASKS_PANEL_SECTION_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASKS_PANEL_ROW_LABEL_TEXT_SIZE_PX, 14.0);
    assert_eq!(TASKS_PANEL_TIME_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASKS_PANEL_STATUS_TEXT_SIZE_PX, 12.0);
    assert_eq!(TASKS_PANEL_LOG_TEXT_SIZE_PX, 12.0);
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_metrics_should_match_web_panel() {
    assert_eq!(TASKS_PANEL_RADIUS_PX, 8.0);
    assert_eq!(TASKS_PANEL_LOG_MAX_HEIGHT_PX, 128.0);
    assert_eq!(TASKS_PANEL_RUNNING_DOT_GAP_PX, 2.0);
    assert_eq!(TASKS_PANEL_RUNNING_DOT_SIZE_PX, 4.0);
}

#[::core::prelude::v1::test]
fn desktop_tasks_panel_relative_time_should_match_web_thresholds() {
    let now = EpochMs::new(100 * 24 * 60 * 60_000).unwrap();
    let ago = |ms: i64| now.as_millis() - ms;

    assert_eq!(relative_time_from(now, ago(59_000)), "now");
    assert_eq!(relative_time_from(now, ago(60_000)), "1m");
    assert_eq!(relative_time_from(now, ago(59 * 60_000)), "59m");
    assert_eq!(relative_time_from(now, ago(60 * 60_000)), "1h");
    assert_eq!(relative_time_from(now, ago(23 * 60 * 60_000)), "23h");
    assert_eq!(relative_time_from(now, ago(24 * 60 * 60_000)), "1d");
    // Days never roll up into weeks here, unlike the sidebar.
    assert_eq!(relative_time_from(now, ago(40 * 24 * 60 * 60_000)), "40d");
}
