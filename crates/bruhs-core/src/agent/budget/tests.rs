use super::*;

#[test]
fn duration_is_explicit_and_invalid_budgets_fail_before_start() {
    assert!(deadline(None).unwrap().is_none());
    assert!(deadline(Some(0)).is_err());
    assert!(deadline(Some(u64::MAX)).is_err());
    assert_eq!(deadline(Some(1)).unwrap().unwrap().1, 1);
}

#[tokio::test]
async fn partial_output_is_drained_before_one_terminal_budget_event() {
    let (sender, mut output) = mpsc::channel(2);
    let (terminal_sender, terminal_receiver) = oneshot::channel();
    sender
        .send(OrchestratorEvent::Query(super::super::QueryEvent::Text(
            "retained partial".into(),
        )))
        .await
        .unwrap();
    terminal_sender
        .send(OrchestratorEvent::ExecutionBudgetExceeded { seconds: 1 })
        .unwrap();
    let mut terminal = Some(terminal_receiver);
    let mut finished = false;
    let first =
        std::future::poll_fn(|cx| poll_next(&mut output, &mut terminal, &mut finished, cx)).await;
    assert!(matches!(
        first,
        Some(OrchestratorEvent::Query(super::super::QueryEvent::Text(_)))
    ));
    let last =
        std::future::poll_fn(|cx| poll_next(&mut output, &mut terminal, &mut finished, cx)).await;
    assert!(matches!(
        last,
        Some(OrchestratorEvent::ExecutionBudgetExceeded { seconds: 1 })
    ));
    assert!(sender
        .send(OrchestratorEvent::Query(super::super::QueryEvent::Text(
            "late".into()
        )))
        .await
        .is_err());
    assert!(
        std::future::poll_fn(|cx| poll_next(&mut output, &mut terminal, &mut finished, cx))
            .await
            .is_none()
    );
}

#[tokio::test]
async fn dropping_an_expired_producer_settles_only_its_registered_tasks() {
    use super::super::{tests::turn_context, BackgroundTaskRegistry, QueryEvent, Sessions};
    use bruhs_models::ids::ThreadId;
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let registry = Arc::new(BackgroundTaskRegistry::new());
    let thread = ThreadId::new_v4();
    let (turn, _receiver) = turn_context(&sessions, &registry, &thread, 1);
    assert!(
        turn.forward(QueryEvent::ToolCall {
            id: "owned-budget-task".into(),
            tool: "Bash".into(),
            input: serde_json::json!({"command":"fixture","run_in_background":true})
        })
        .await
    );
    let ids = turn.tasks.lock().unwrap().clone();
    assert_eq!(ids.len(), 1);
    drop(turn);
    assert_eq!(
        registry.get(&ids[0]).unwrap().status,
        crate::models::TaskStatus::Killed
    );
}
