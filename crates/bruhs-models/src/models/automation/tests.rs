use super::*;

fn compare_new_preview_with_id_lookup(operations: Vec<WorkflowOperation>, allowed: bool) {
    let mut expected = AutomationState::default();
    for domain in AgentDomain::ALL {
        expected
            .permissions
            .set(domain, AgentAccess::Write, allowed);
    }
    expected.create_workflow(
        "Existing history",
        vec![WorkflowOperation::CreateTask {
            title: "Old".into(),
        }],
        1,
    );
    let mut actual = expected.clone();
    let expected_id = expected.create_workflow("New preview", operations.clone(), 42);
    let expected_preview = expected.preview(&expected_id, 42);
    let (actual_id, actual_preview) = actual.create_workflow_preview("New preview", operations, 42);
    assert_eq!(actual_preview, expected_preview);
    let appended = actual.workflows.last_mut().expect("new draft");
    assert_eq!(appended.id, actual_id);
    appended.id = expected_id.clone();
    if expected_preview.is_some() {
        let event = actual.audit.last_mut().expect("preview audit");
        assert_eq!(event.workflow_id.as_deref(), Some(actual_id.as_str()));
        event.workflow_id = Some(expected_id);
        event.id = expected.audit.last().expect("reference audit").id.clone();
    }
    assert_eq!(actual, expected);
}

#[test]
fn appended_previews_match_id_based_state_and_capability_checks() {
    for allowed in [false, true] {
        compare_new_preview_with_id_lookup(
            vec![
                WorkflowOperation::CreateTask {
                    title: "Task ΟΣ".into(),
                },
                WorkflowOperation::CreateKnowledgeNote {
                    title: "Café".into(),
                    body: "Reviewed content".into(),
                },
            ],
            allowed,
        );
    }
}

#[test]
fn invalid_appended_previews_preserve_the_unpreviewed_draft() {
    for operations in [
        vec![],
        vec![WorkflowOperation::CreateTask { title: " ".into() }],
        vec![
            WorkflowOperation::CreateTask {
                title: "Too many steps".into()
            };
            129
        ],
    ] {
        compare_new_preview_with_id_lookup(operations, true);
    }
}

#[test]
fn id_based_preview_keeps_first_match_behavior_for_duplicate_ids() {
    let mut state = AutomationState::default();
    for title in ["First", "Second"] {
        let mut workflow = Workflow::draft(
            title,
            vec![WorkflowOperation::CreateTask {
                title: title.into(),
            }],
            1,
        );
        workflow.id = "duplicate".into();
        state.workflows.push(workflow);
    }
    state.preview("duplicate", 2).expect("first workflow");
    assert_eq!(state.workflows[0].status, WorkflowStatus::Previewed);
    assert_eq!(state.workflows[1].status, WorkflowStatus::Draft);
    assert_eq!(state.audit.len(), 1);
}

#[test]
fn finance_workflow_amounts_are_exact_strings_and_accept_legacy_integers() {
    for amount_minor in [-9_007_199_254_740_993, i64::MAX, 123] {
        let operation = WorkflowOperation::AddFinanceTransaction {
            merchant: "Receipt".into(),
            category: "Other".into(),
            amount_minor,
        };
        let mut encoded = serde_json::to_value(&operation).unwrap();
        assert_eq!(encoded["amount_minor"], amount_minor.to_string());
        assert_eq!(
            serde_json::from_value::<WorkflowOperation>(encoded.clone()).unwrap(),
            operation
        );
        encoded["amount_minor"] = amount_minor.into();
        assert_eq!(
            serde_json::from_value::<WorkflowOperation>(encoded).unwrap(),
            operation
        );
    }
}

#[test]
fn declined_proposal_is_terminal_and_retains_its_audit() {
    let mut state = AutomationState::default();
    let id = state.create_workflow("Decline", focus_workflow(), 1);
    state.preview(&id, 2).expect("preview");
    assert!(state.decline_workflow(&id, 3));
    assert_eq!(state.workflows[0].status, WorkflowStatus::Declined);
    assert!(state.workflows[0].previewed_operations.is_none());
    assert!(state.jobs.is_empty());
    assert!(state
        .audit
        .iter()
        .any(|entry| entry.kind == AuditKind::Declined));
    assert!(state.preview(&id, 4).is_none());
    assert!(state.start_job(&id, 5).is_none());
    assert!(!state.decline_workflow(&id, 6));
    let restored: AutomationState =
        serde_json::from_str(&serde_json::to_string(&state).expect("encode")).expect("decode");
    assert_eq!(restored.workflows[0].status, WorkflowStatus::Declined);
}

#[test]
fn started_workflow_cannot_be_declined() {
    let mut state = AutomationState::default();
    state
        .permissions
        .set(AgentDomain::Tasks, AgentAccess::Write, true);
    let id = state.create_workflow(
        "Start",
        vec![WorkflowOperation::CreateTask {
            title: "Keep".into(),
        }],
        1,
    );
    state.preview(&id, 2).expect("preview");
    state.start_job(&id, 3).expect("job");
    assert!(!state.decline_workflow(&id, 4));
    assert_eq!(state.workflows[0].status, WorkflowStatus::Running);
}

fn focus_workflow() -> Vec<WorkflowOperation> {
    vec![
        WorkflowOperation::CreateTask {
            title: "Write launch brief".into(),
        },
        WorkflowOperation::CreateCalendarEvent {
            title: "Launch focus".into(),
            start_at_ms: 1_000.0,
            end_at_ms: 2_000.0,
        },
        WorkflowOperation::AddCapture {
            content: "Protected focus plan".into(),
        },
    ]
}

#[test]
fn tool_registry_covers_read_and_write_for_every_domain() {
    let tools = agent_tool_definitions();
    assert_eq!(tools.len(), AgentDomain::ALL.len() * 2);
    for domain in AgentDomain::ALL {
        assert!(tools
            .iter()
            .any(|tool| tool.domain == domain && tool.access == AgentAccess::Read));
        assert!(tools
            .iter()
            .any(|tool| tool.domain == domain && tool.access == AgentAccess::Write));
    }
}

#[test]
fn dry_run_blocks_writes_until_every_domain_is_granted() {
    let mut state = AutomationState::default();
    let id = state.create_workflow("Focus", focus_workflow(), 1);
    let preview = state.preview(&id, 2).expect("workflow");
    assert!(!preview.allowed);
    assert_eq!(preview.blocked_domains.len(), 3);
    for domain in [
        AgentDomain::Tasks,
        AgentDomain::Calendar,
        AgentDomain::Capture,
    ] {
        state.permissions.set(domain, AgentAccess::Write, true);
    }
    assert!(state.preview(&id, 3).expect("workflow").allowed);
}

#[test]
fn background_job_resumes_and_rollback_reverts_in_reverse_safe_state() {
    let mut state = AutomationState::default();
    for domain in [
        AgentDomain::Tasks,
        AgentDomain::Calendar,
        AgentDomain::Capture,
    ] {
        state.permissions.set(domain, AgentAccess::Write, true);
    }
    let workflow_id = state.create_workflow("Focus", focus_workflow(), 1);
    assert!(state.preview(&workflow_id, 2).expect("workflow").allowed);
    let job_id = state.start_job(&workflow_id, 3).expect("job");
    assert!(state.complete_step(&job_id, "task-1", 4));
    assert!(state.pause_job(&job_id, 5));
    assert!(state.resume_job(&job_id, 6));
    assert!(state.complete_step(&job_id, "event-1", 7));
    assert!(state.complete_step(&job_id, "capture-1", 8));
    assert!(state.mark_rolled_back(&workflow_id, 9));
    let workflow = state
        .workflows
        .iter()
        .find(|workflow| workflow.id == workflow_id)
        .expect("workflow");
    assert_eq!(workflow.status, WorkflowStatus::RolledBack);
    assert!(workflow
        .steps
        .iter()
        .all(|step| step.status == WorkflowStepStatus::Reverted));
}

#[test]
fn suggestions_are_dismissible_and_rate_limited() {
    let mut state = AutomationState::default();
    state.suggestions.push(ProactiveSuggestion {
        id: "focus".into(),
        title: "Protect focus".into(),
        explanation: "Two overdue tasks share a deadline.".into(),
        evidence: "2 overdue tasks".into(),
        domain: AgentDomain::Tasks,
        operations: focus_workflow(),
        dismissed: false,
        shown_count: 0,
        last_shown_at_ms: None,
    });
    assert!(state.mark_suggestion_surfaced("focus", 100));
    assert!(state.surfaceable_suggestions(101).is_empty());
    assert_eq!(
        state
            .surfaceable_suggestions(100 + SUGGESTION_COOLDOWN_MS + 1)
            .len(),
        1
    );
    assert!(state.dismiss_suggestion("focus", 200));
    assert!(state
        .surfaceable_suggestions(100 + 2 * SUGGESTION_COOLDOWN_MS)
        .is_empty());
}

/// PM-39: both apps word the focus suggestion as the web's Today did and
/// count only unfinished tasks, which Today passes in.
#[test]
fn the_focus_suggestion_counts_unfinished_tasks_once_they_exist() {
    let suggestion = protect_focus_suggestion(3, 3, 0);
    assert_eq!(suggestion.id, PROTECT_FOCUS_SUGGESTION_ID);
    assert_eq!(suggestion.title, "Protect a focus block");
    assert_eq!(
        suggestion.explanation,
        "A task, calendar block, and local note can be reviewed as one reversible transaction."
    );
    assert_eq!(
        suggestion.evidence,
        "3 unfinished tasks and 3 calendar entries are stored locally."
    );
    assert_eq!(suggestion.operations, focus_workflow_operations(0));
    assert_eq!(
        protect_focus_suggestion(1, 1, 0).evidence,
        "1 unfinished task and 1 calendar entry are stored locally."
    );

    let mut state = AutomationState::default();
    assert!(
        !state.offer_focus_suggestion(0, 4, 0),
        "nothing to focus on yet"
    );
    assert!(state.suggestions.is_empty());
    assert!(state.offer_focus_suggestion(2, 0, 0));
    assert!(state.dismiss_suggestion(PROTECT_FOCUS_SUGGESTION_ID, 1));
    assert!(
        !state.offer_focus_suggestion(5, 5, 2),
        "a dismissed suggestion is not offered again"
    );
    assert_eq!(state.suggestions.len(), 1);
    assert_eq!(
        state.suggestions[0].evidence,
        "2 unfinished tasks and 0 calendar entries are stored locally."
    );
}
