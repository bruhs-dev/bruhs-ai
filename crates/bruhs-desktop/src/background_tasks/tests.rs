use super::*;
use bruhs_core::TaskKind;
use serde_json::json;

fn task() -> BackgroundTask {
    BackgroundTask {
        id: "task".into(),
        thread_id: "thread".into(),
        parent_task_id: None,
        kind: TaskKind::Swarm,
        label: "Inspect fruit".into(),
        status: TaskStatus::Running,
        started_at: 90_000,
        ended_at: Some(120_000),
        exit_code: None,
        meta: json!({"args":"secret", "model":" model ", "workspace":" a ", "swarm_title":" team ", "prompt":"no"}),
        log_tail: String::new(),
    }
}

#[test]
fn task_subtitle_selects_only_named_fields_in_desktop_order() {
    let mut t = task();
    assert_eq!(subtitle(&t).as_deref(), Some("team, model, a"));
    t.meta = json!({"swarm_title":" ", "model":" inherit ", "workspace":42, "prompt":"secret"});
    assert_eq!(subtitle(&t), None);
    t.meta = json!({"workspace":" Orchard ", "model":{"name":"test"}});
    assert_eq!(subtitle(&t).as_deref(), Some("Orchard"));
    t.meta = serde_json::Value::Null;
    assert_eq!(subtitle(&t), None);
}

#[test]
fn recent_tasks_never_substitute_start_time_for_missing_end() {
    let mut t = task();
    assert_eq!(timestamp_ms(&t), Some(90_000));
    for status in [TaskStatus::Exited, TaskStatus::Killed, TaskStatus::Failed] {
        t.status = status;
        t.ended_at = Some(120_000);
        assert_eq!(timestamp_ms(&t), Some(120_000));
        t.ended_at = None;
        assert_eq!(timestamp_ms(&t), None);
    }
}
