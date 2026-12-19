use super::*;

#[test]
fn explicit_clock_preserves_timestamp_and_new_task_defaults() {
    let task = WorkItem::new_at("Local task", 1_790_841_600_123);
    assert_eq!(task.created_at, 1_790_841_600_123);
    assert_eq!(task.updated_at, task.created_at);
    assert_eq!(task.title, "Local task");
    assert_eq!(task.status, WorkItemStatus::Backlog);
    assert_eq!(task.priority, Priority::None);
    assert_eq!(task.planning, WorkItemPlanning::default());
    assert!(task.project_id.is_none());
    assert!(task.description.is_none());
    assert!(task.due_date.is_none());
    assert!(Uuid::parse_str(&task.id).is_ok());
    assert_ne!(task.id, WorkItem::new_at("Local task", task.created_at).id);
}

#[test]
fn status_and_priority_parse_their_string_forms() {
    for status in WorkItemStatus::all() {
        assert_eq!(status.as_str().parse::<WorkItemStatus>(), Ok(*status));
    }
    for priority in Priority::all() {
        assert_eq!(priority.as_str().parse::<Priority>(), Ok(*priority));
    }
    assert_eq!(
        "InProgress".parse::<WorkItemStatus>(),
        Err(UnknownVariant::new("task status", "InProgress"))
    );
    assert!("".parse::<Priority>().is_err());
}

#[test]
fn legacy_task_gets_empty_planning_metadata() {
    let task: WorkItem = serde_json::from_str(
            r#"{"id":"t","project_id":null,"title":"Legacy","description":null,"status":"Todo","priority":"None","due_date":null,"created_at":0,"updated_at":0}"#,
        )
        .unwrap();
    assert_eq!(task.planning, WorkItemPlanning::default());
    assert!(task.source.is_none());
    assert!(serde_json::to_value(task).unwrap().get("source").is_none());
}

#[test]
fn meeting_source_survives_task_edits_and_serialization_without_using_titles_as_identity() {
    let source = WorkItemSource::Meeting {
        meeting_id: "recording-a".into(),
        title: "Weekly sync".into(),
    };
    let same_title = WorkItemSource::Meeting {
        meeting_id: "recording-b".into(),
        title: "Weekly sync".into(),
    };
    assert!(source.is_meeting("recording-a"));
    assert!(!same_title.is_meeting("recording-a"));
    let mut task = WorkItem::new_at("Suggested action", 10);
    task.source = Some(source.clone());
    task.title = "User edited action".into();
    task.description = Some("User replaced all generated prose".into());
    task.status = WorkItemStatus::Done;
    let restored: WorkItem = serde_json::from_slice(&serde_json::to_vec(&task).unwrap()).unwrap();
    assert_eq!(restored.source, Some(source));
    assert_eq!(restored.title, task.title);
    assert_eq!(restored.status, WorkItemStatus::Done);
}
