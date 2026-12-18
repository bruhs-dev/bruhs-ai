use super::*;

#[test]
fn a_focus_block_finds_its_source_task() {
    let planning = WorkItemPlanning {
        time_block_event_ids: vec!["block-1".into(), "block-2".into()],
        ..WorkItemPlanning::default()
    };
    assert!(planning.has_time_block("block-2"));
    assert!(!planning.has_time_block("block"));
    assert!(!WorkItemPlanning::default().has_time_block("block-1"));
}

fn task(id: &str, title: &str, priority: Priority) -> WorkItem {
    let mut item = WorkItem::new(title);
    item.id = id.to_string();
    item.status = WorkItemStatus::Todo;
    item.priority = priority;
    item
}

fn event(id: &str, start_at_ms: f64, end_at_ms: f64) -> CalendarEvent {
    CalendarEvent {
        id: id.to_string(),
        title: "Busy".to_string(),
        start_at_ms,
        end_at_ms,
        all_day: false,
        color: None,
        notes: None,
        created_at: 0,
        updated_at: 0,
        source: Default::default(),
        google_event_id: None,
        calendar_id: None,
        attendees: Vec::new(),
        organizer: None,
        location: None,
        conferencing: None,
        recurring_event_id: None,
        html_link: None,
    }
}

#[test]
fn proposal_prioritizes_and_avoids_calendar_conflicts() {
    let day = 1_800_000_000_000.0;
    let nine = day + 9.0 * 60.0 * MINUTE_MS;
    let busy = event("meeting", nine + 30.0 * MINUTE_MS, nine + 90.0 * MINUTE_MS);
    let low = task("low", "Later", Priority::Low);
    let mut urgent = task("urgent", "First", Priority::Urgent);
    urgent.planning.estimate_minutes = Some(30);

    let proposal = propose_day_plan(nine, day, &[low, urgent], &[busy]);

    assert_eq!(proposal.blocks.len(), 2);
    assert_eq!(proposal.blocks[0].task_id, "urgent");
    assert_eq!(proposal.blocks[0].start_at_ms, nine);
    assert_eq!(proposal.blocks[1].start_at_ms, nine + 90.0 * MINUTE_MS);
    assert_eq!(proposal.busy_blocks_respected, 1);
}

#[test]
fn large_proposals_keep_top_fifty_order_and_total_unscheduled_count() {
    let day = 1_800_000_000_000.0;
    let tasks = (0..200)
        .map(|i| {
            let mut task = task(&format!("task-{i:03}"), "Task", Priority::Medium);
            task.updated_at = (i * 17) % 200;
            task
        })
        .collect::<Vec<_>>();
    let mut ranked = tasks.clone();
    ranked.sort_by_key(|task| Reverse(task.updated_at));
    let proposal = propose_day_plan(day + 9.0 * 60.0 * MINUTE_MS, day, &tasks, &[]);
    assert_eq!(
        proposal
            .blocks
            .iter()
            .map(|block| &block.task_id)
            .collect::<Vec<_>>(),
        ranked[..6].iter().map(|task| &task.id).collect::<Vec<_>>()
    );
    assert_eq!(proposal.unscheduled_count, 194);
    assert_eq!(
        proposal.unscheduled_task_ids,
        ranked[6..50]
            .iter()
            .map(|task| task.id.clone())
            .collect::<Vec<_>>()
    );

    let full_day = propose_day_plan(day + 18.0 * 60.0 * MINUTE_MS, day, &tasks, &[]);
    assert!(full_day.blocks.is_empty());
    assert_eq!(full_day.unscheduled_count, 200);
    assert_eq!(
        full_day.unscheduled_task_ids,
        ranked[..50]
            .iter()
            .map(|task| task.id.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn proposal_excludes_waiting_blocked_and_already_scheduled_work() {
    let day = 1_800_000_000_000.0;
    let mut done = task("done", "Prerequisite", Priority::None);
    done.status = WorkItemStatus::Done;
    let mut ready = task("ready", "Ready", Priority::High);
    ready.planning.dependency_ids.push("done".to_string());
    let mut blocked = task("blocked", "Blocked", Priority::Urgent);
    blocked.planning.dependency_ids.push("missing".to_string());
    let mut waiting = task("waiting", "Waiting", Priority::Urgent);
    waiting.planning.waiting_on = Some("Alex".to_string());
    let mut scheduled = task("scheduled", "Scheduled", Priority::Urgent);
    scheduled
        .planning
        .time_block_event_ids
        .push("event".to_string());

    let proposal = propose_day_plan(
        day + 9.0 * 60.0 * MINUTE_MS,
        day,
        &[done, ready, blocked, waiting, scheduled],
        &[],
    );

    assert_eq!(proposal.blocks.len(), 1);
    assert_eq!(proposal.blocks[0].task_id, "ready");
}

#[test]
fn recurrence_advances_across_calendar_edges() {
    assert_eq!(
        next_recurrence_date("2026-09-11", RecurrenceRule::Weekdays).as_deref(),
        Some("2026-09-14")
    );
    assert_eq!(
        next_recurrence_date("2024-01-31", RecurrenceRule::Monthly).as_deref(),
        Some("2024-02-29")
    );
    assert_eq!(
        next_recurrence_date("2026-12-31", RecurrenceRule::Daily).as_deref(),
        Some("2027-01-01")
    );
}

#[test]
fn overdue_waiting_follow_ups_and_decisions_read_open_and_recent_work() {
    let now = 1_800_000_000_000.0;
    let waiting = WorkItemPlanning {
        waiting_on: Some("Sam".to_string()),
        ..WorkItemPlanning::default()
    };
    let blank = WorkItemPlanning {
        waiting_on: Some("  ".to_string()),
        ..WorkItemPlanning::default()
    };
    assert!(task_is_overdue(false, Some("2026-09-09"), "2026-09-10"));
    assert!(!task_is_overdue(false, Some("2026-09-10"), "2026-09-10"));
    assert!(!task_is_overdue(true, Some("2026-09-09"), "2026-09-10"));
    assert!(!task_is_overdue(false, None, "2026-09-10"));
    assert!(task_is_waiting(false, &waiting));
    assert!(!task_is_waiting(true, &waiting));
    assert!(!task_is_waiting(false, &blank));

    let observation = |text: &str, at: f64| super::super::PersonObservation {
        at_meeting_id: "meeting".to_string(),
        kind: ObservationKind::ActionItemOwner,
        text: text.to_string(),
        created_at: EpochMs::saturating_from_f64(at).as_millis(),
    };
    let mut person = PersonProfile::new("Sam");
    person
        .observations
        .push(observation("Old", now - 20.0 * 1_440.0 * MINUTE_MS));
    person
        .observations
        .push(observation("Earlier", now - 60.0 * MINUTE_MS));
    person.observations.push(observation("Latest", now));
    let follow_ups = recent_follow_ups([&person], now);
    assert_eq!(
        follow_ups
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["Latest", "Earlier"],
        "two weeks back, newest first"
    );

    let meeting = |title: &str, at: f64| {
        let mut meeting = Meeting::new(title, at);
        meeting.summary = Some(super::super::MeetingSummary {
            tldr: String::new(),
            action_items: Vec::new(),
            decisions: vec![format!("{title} decision")],
            topics: Vec::new(),
            generated_by: "test".to_string(),
            generated_at: 0,
        });
        meeting
    };
    let decisions = recent_decisions(
        &[
            meeting("Old", now - 20.0 * 1_440.0 * MINUTE_MS),
            meeting("Launch", now - 60.0 * MINUTE_MS),
            meeting("Standup", now),
        ],
        now,
    );
    assert_eq!(
        decisions
            .iter()
            .map(|item| item.meeting_title.as_str())
            .collect::<Vec<_>>(),
        ["Standup", "Launch"]
    );
}
