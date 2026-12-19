use super::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

fn make_registry() -> BackgroundTaskRegistry {
    BackgroundTaskRegistry::new()
}

#[test]
fn test_register() {
    let registry = make_registry();
    let events: Arc<Mutex<Vec<TaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let events_clone = events.clone();
    registry.subscribe(move |e| {
        events_clone.lock().unwrap().push(e.clone());
    });

    let task = registry.register("thread-1", TaskKind::Shell, "echo hello", json!({}));

    assert!(!task.id.is_empty());
    assert_eq!(task.thread_id, "thread-1");
    assert_eq!(task.label, "echo hello");
    assert_eq!(task.status, TaskStatus::Running);
    assert!(task.ended_at.is_none());
    assert!(task.exit_code.is_none());

    let stored = registry.get(&task.id).expect("task should be stored");
    assert_eq!(stored.id, task.id);

    let evts = events.lock().unwrap();
    assert_eq!(evts.len(), 1);
    match &evts[0] {
        TaskEvent::Created(t) => assert_eq!(t.id, task.id),
        _ => panic!("expected Created event"),
    }
}

#[test]
fn test_mark_stream_ended() {
    let registry = make_registry();
    let events: Arc<Mutex<Vec<TaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let events_clone = events.clone();
    registry.subscribe(move |e| {
        events_clone.lock().unwrap().push(e.clone());
    });

    let t1 = registry.register("thread-A", TaskKind::Shell, "task 1", json!({}));
    let t2 = registry.register("thread-A", TaskKind::Shell, "task 2", json!({}));
    // Register a task on a different thread — should not be affected
    let t3 = registry.register("thread-B", TaskKind::Shell, "task 3", json!({}));

    registry.mark_stream_ended("thread-A");

    let stored1 = registry.get(&t1.id).unwrap();
    let stored2 = registry.get(&t2.id).unwrap();
    let stored3 = registry.get(&t3.id).unwrap();

    assert_eq!(stored1.status, TaskStatus::Exited);
    assert!(stored1.ended_at.is_some());
    assert_eq!(stored2.status, TaskStatus::Exited);
    assert!(stored2.ended_at.is_some());
    // Thread-B task must remain Running
    assert_eq!(stored3.status, TaskStatus::Running);

    // 2 Created + 2 Updated events for thread-A tasks, 1 Created for thread-B
    let updated_count = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, TaskEvent::Updated(_)))
        .count();
    assert_eq!(updated_count, 2);
}

#[test]
fn test_append_log() {
    let registry = make_registry();
    let task = registry.register("thread-1", TaskKind::Shell, "log test", json!({}));

    // Append something well under the limit
    registry.append_log(&task.id, "hello\n");
    let stored = registry.get(&task.id).unwrap();
    assert_eq!(stored.log_tail, "hello\n");

    // Append enough to exceed LOG_TAIL_MAX (64 KiB)
    let big_chunk = "x".repeat(LOG_TAIL_MAX);
    registry.append_log(&task.id, &big_chunk);
    let stored = registry.get(&task.id).unwrap();
    assert!(
        stored.log_tail.len() <= LOG_TAIL_MAX,
        "log_tail should be capped at LOG_TAIL_MAX, got {}",
        stored.log_tail.len()
    );
    // The tail should end with the big chunk's suffix
    assert!(stored.log_tail.ends_with('x'));
}

#[test]
fn test_remove() {
    let registry = make_registry();
    let events: Arc<Mutex<Vec<TaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let events_clone = events.clone();
    registry.subscribe(move |e| {
        events_clone.lock().unwrap().push(e.clone());
    });

    let task = registry.register("thread-1", TaskKind::Shell, "remove me", json!({}));

    let mut changes = registry.watch_changes();
    changes.mark_unchanged();

    // Can't remove a running task
    assert_eq!(
        registry.remove(&task.id),
        Err(RemoveTaskError::StillRunning(task.id.clone()))
    );
    assert!(registry.get(&task.id).is_some(), "task should still exist");
    assert!(
        !changes.has_changed().unwrap(),
        "a refused removal changes nothing"
    );

    // Transition to Exited then remove
    registry.update(&task.id, TaskUpdate::exited(now_ms(), 0));
    assert_eq!(registry.remove(&task.id), Ok(()));
    assert!(registry.get(&task.id).is_none(), "task should be gone");
    assert!(changes.has_changed().unwrap(), "changes are announced");
    assert_eq!(
        registry.remove(&task.id),
        Err(RemoveTaskError::NotFound(task.id.clone()))
    );

    let evts = events.lock().unwrap();
    let removed_events: Vec<_> = evts
        .iter()
        .filter(|e| matches!(e, TaskEvent::Removed(_)))
        .collect();
    assert_eq!(removed_events.len(), 1);
    match &removed_events[0] {
        TaskEvent::Removed(id) => assert_eq!(id, &task.id),
        _ => unreachable!(),
    }
    drop(evts);
}

#[test]
fn test_unsubscribe() {
    let registry = make_registry();
    let count: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let count_clone = count.clone();

    let idx = registry.subscribe(move |_| {
        *count_clone.lock().unwrap() += 1;
    });

    registry.register("thread-1", TaskKind::Shell, "task", json!({}));
    assert_eq!(*count.lock().unwrap(), 1);

    registry.unsubscribe(idx);
    registry.register("thread-1", TaskKind::Shell, "task2", json!({}));
    // Count must not increase after unsubscribe
    assert_eq!(*count.lock().unwrap(), 1);
}

#[test]
fn test_registry_is_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<BackgroundTaskRegistry>();
    assert_send_sync::<Arc<BackgroundTaskRegistry>>();
}

/// Listeners used to run under the listener mutex, so one that touched
/// the subscriptions deadlocked the registry.
#[test]
fn listeners_may_call_back_into_the_registry() {
    let registry = Arc::new(make_registry());
    let inner = Arc::clone(&registry);
    registry.subscribe(move |event| {
        if matches!(event, TaskEvent::Created(_)) {
            let index = inner.subscribe(|_| {});
            inner.unsubscribe(index);
            let _ = inner.get_all();
        }
    });
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let worker = Arc::clone(&registry);
    std::thread::spawn(move || {
        worker.register("thread-1", TaskKind::Shell, "reentrant", json!({}));
        done_tx.send(()).unwrap();
    });
    done_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("register deadlocked in a re-entrant listener");
}

#[test]
fn finished_tasks_beyond_the_cap_are_evicted_oldest_first() {
    let registry = make_registry();
    let removed: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let removed_clone = removed.clone();
    registry.subscribe(move |e| {
        if let TaskEvent::Removed(id) = e {
            removed_clone.lock().unwrap().push(id.clone());
        }
    });

    let running = registry.register("live", TaskKind::Shell, "still running", json!({}));
    let mut finished = Vec::new();
    for i in 0..(MAX_FINISHED_TASKS + 3) {
        let task = registry.register("t", TaskKind::Shell, format!("task {i}"), json!({}));
        registry.update(&task.id, TaskUpdate::exited(i64::try_from(i).unwrap(), 0));
        finished.push(task.id);
    }

    assert_eq!(registry.get_all().len(), MAX_FINISHED_TASKS + 1);
    assert!(registry.get(&running.id).is_some(), "running tasks stay");
    assert_eq!(*removed.lock().unwrap(), finished[..3].to_vec());
    for id in &finished[..3] {
        assert!(registry.get(id).is_none());
    }

    // Finishing a whole thread evicts too.
    for _ in 0..5 {
        registry.register("bulk", TaskKind::Shell, "bulk", json!({}));
    }
    registry.mark_stream_ended("bulk");
    let finished_count = registry
        .get_all()
        .iter()
        .filter(|t| t.status != TaskStatus::Running)
        .count();
    assert_eq!(finished_count, MAX_FINISHED_TASKS);
}
