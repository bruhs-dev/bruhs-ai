use super::listing;
use bruhs_core::{BackgroundTask, TaskKind, TaskStatus};
use bruhs_models::EpochMs;
use serde_json::json;

#[test]
fn task_listing_filters_metadata_and_keeps_the_matching_registry_state() {
    use TaskKind::{BackgroundAgent, Shell, Subagent, Swarm};
    use TaskStatus::{Exited, Failed, Killed, Running};
    let inputs = [
        (Swarm, Running, None, Some(10), "Teamwork · Running"),
        (Shell, Exited, Some(0), Some(22), "Shell · Done"),
        (Subagent, Exited, Some(44), None, "Subagent · Failed"),
        (
            BackgroundAgent,
            Killed,
            None,
            Some(i64::MAX),
            "Agent · Stopped",
        ),
        (Shell, Failed, None, Some(i64::MIN), "Shell · Failed"),
    ];
    let meta = json!({"args":"secret", "model":" inherit ", "workspace":" a ", "swarm_title":" team ", "prompt":"no"});
    let tasks = inputs
        .iter()
        .map(|(kind, status, exit_code, ended_at, name)| BackgroundTask {
            id: (*name).into(),
            thread_id: "thread".into(),
            parent_task_id: None,
            kind: *kind,
            label: "Inspect fruit".into(),
            status: status.clone(),
            started_at: 3,
            ended_at: *ended_at,
            exit_code: *exit_code,
            meta: meta.clone(),
            log_tail: "Private log".into(),
        })
        .collect();
    let result = listing(5, tasks);
    assert_eq!(result.snapshot.version, 5);
    assert_eq!(result.snapshot.tasks.len(), inputs.len());
    assert_eq!(result.details.len(), inputs.len());
    for (index, task) in result.snapshot.tasks.iter().enumerate() {
        assert_eq!(task.status, inputs[index].4);
        assert_eq!(task.running, index == 0);
        assert_eq!(task.log, "Private log");
        let details = &result.details[&task.id];
        assert_eq!(details.subtitle.as_deref(), Some("team, a"));
        assert_eq!(
            details.timestamp.map(EpochMs::as_millis),
            [Some(3), Some(22), None, None, None][index]
        );
    }
}
