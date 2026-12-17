use super::{
    AgentAccess, AgentDomain, BridgeResponse, Change, DesktopAction, DesktopPriority, DesktopRead,
    DesktopWorkItem, DesktopWorkItemStatus, EpochMs, Scope, WorkspaceBridge,
};
use crate::views::workspace::mcp_bridge::tests::{call, connect, fixture};
use bruhs_core::workspace_bridge::BridgeRequest;
use bruhs_models::WorkflowOperation;
use gpui::TestAppContext;

fn task() -> DesktopWorkItem {
    DesktopWorkItem {
        id: "task-1".into(),
        title: "First".into(),
        project_id: None,
        description: None,
        status: DesktopWorkItemStatus::Todo,
        priority: DesktopPriority::Medium,
        due_date: None,
        planning: Default::default(),
        source: None,
        updated_at: EpochMs::now(),
    }
}

#[gpui::test]
async fn review_rechecks_grants_and_undo_preserves_subsequent_user_edits(cx: &mut TestAppContext) {
    let (w, cx) = fixture(cx);
    connect(&w, cx).await;
    let request = BridgeRequest::DesktopReview {
        request_id: Some("task".into()),
        dry_run: false,
        action: DesktopAction::Complete {
            domain: AgentDomain::Tasks,
            target_id: "task-1".into(),
            completed: true,
        },
    };
    w.update_in(cx, |w, _, _| w.work_items.push(task()));
    assert!(matches!(
        call(&w, cx, request.clone()).await,
        BridgeResponse::Error(_)
    ));
    w.update_in(cx, |w, _, _| {
        w.automation_state
            .permissions
            .set(AgentDomain::Tasks, AgentAccess::Write, true)
    });
    for _ in 0..2 {
        assert!(
            matches!(call(&w,cx,request.clone()).await,BridgeResponse::Ok(v) if v["status"]=="pending")
        );
    }
    w.update_in(cx, |w, window, cx| {
        assert_eq!(w.mcp_bridge.control.reviews.len(), 1);
        assert_eq!(w.work_items[0].status, DesktopWorkItemStatus::Todo);
        w.automation_state
            .permissions
            .set(AgentDomain::Tasks, AgentAccess::Write, false);
        w.decide_action("task", false, window, cx);
        assert_eq!(w.work_items[0].status, DesktopWorkItemStatus::Todo);
        w.automation_state
            .permissions
            .set(AgentDomain::Tasks, AgentAccess::Write, true);
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("mcp-approve-task").expect("review button");
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let status = call(
        &w,
        cx,
        BridgeRequest::DesktopStatus {
            request_id: "task".into(),
        },
    )
    .await;
    assert!(
        matches!(status,BridgeResponse::Ok(ref v) if v["status"]=="applied"),
        "{status:?}"
    );
    w.update_in(cx, |w, window, cx| {
        assert_eq!(w.work_items[0].status, DesktopWorkItemStatus::Done);
        w.work_items[0].title = "New user title".into();
        w.decide_action("task", true, window, cx);
        assert!(w.action_status("task").unwrap()["error"].is_string());
        assert_eq!(w.work_items[0].title, "New user title");
        assert_eq!(w.work_items[0].status, DesktopWorkItemStatus::Done);
    });
}

#[gpui::test]
async fn local_edits_and_deletes_are_conditional_and_reversible(cx: &mut TestAppContext) {
    let (w, cx) = fixture(cx);
    w.update_in(cx, |w, _, cx| {
        w.work_items.push(task());
        let edit = DesktopAction::UpdateRecord {
            target_id: "task-1".into(),
            replacement: WorkflowOperation::CreateTask {
                title: "Revised".into(),
            },
        };
        let change = Change::prepare(w, &edit, cx).unwrap().unwrap();
        w.work_items[0].title = "Concurrent".into();
        assert!(change.apply(w, false, cx).is_err());
        w.work_items[0].title = "First".into();
        change.apply(w, false, cx).unwrap();
        assert_eq!(w.work_items[0].title, "Revised");
        change.apply(w, true, cx).unwrap();
        assert_eq!(w.work_items[0].title, "First");
        let delete = DesktopAction::DeleteRecord {
            domain: AgentDomain::Tasks,
            target_id: "task-1".into(),
        };
        let change = Change::prepare(w, &delete, cx).unwrap().unwrap();
        change.apply(w, false, cx).unwrap();
        assert!(w.work_items.is_empty());
        w.work_items.push(task());
        assert!(change.apply(w, true, cx).is_err());
        w.work_items.clear();
        change.apply(w, true, cx).unwrap();
        assert_eq!(w.work_items[0].title, "First");
    });
}

#[gpui::test]
async fn additional_permissions_are_independent_and_reset_on_disconnect(cx: &mut TestAppContext) {
    let (w, cx) = fixture(cx);
    connect(&w, cx).await;
    for read in [
        DesktopRead::Settings,
        DesktopRead::Mailboxes { offset: 0 },
        DesktopRead::Crew { offset: 0 },
        DesktopRead::Integrations { offset: 0 },
    ] {
        assert!(matches!(
            call(&w, cx, BridgeRequest::DesktopRead { read }).await,
            BridgeResponse::Error(_)
        ));
    }
    w.update_in(cx, |w, _, _| {
        w.mcp_bridge.control.grants.insert((Scope::Settings, false));
    });
    assert!(
        matches!(call(&w,cx,BridgeRequest::DesktopRead{read:DesktopRead::Settings}).await,BridgeResponse::Ok(v) if v["thread_notifications"].is_object())
    );
    w.update_in(cx, |w, _, _| {
        assert!(w
            .authorize_change(&DesktopAction::SetNotifications { in_app: false })
            .is_err());
        w.mcp_bridge = WorkspaceBridge::default();
        assert!(w.mcp_bridge.control.grants.is_empty());
    });
}

fn has_private_mail_metadata(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Object(fields) => fields.iter().any(|(key, child)| {
            ["attachments", "bcc", "headers", "external_thread_id"]
                .iter()
                .any(|name| key.contains(name))
                || has_private_mail_metadata(child)
        }),
        Value::Array(items) => items.iter().any(has_private_mail_metadata),
        Value::String(text) => text.contains("old-generation") || text.contains("provider-part"),
        _ => false,
    }
}

#[test]
fn connected_mail_distinguishes_bcc_fields_from_message_ids() {
    use serde_json::json;
    let message = json!({"records":[{"id":"f42aeca3-8bcc-4015-a209-252a439a08ea"}]});
    assert!(!has_private_mail_metadata(&message));
    for field in ["attachments", "bcc", "headers", "external_thread_id"] {
        let leaked = json!({"records":[{"nested":{(field):["hidden@example.test"]}}]});
        assert!(has_private_mail_metadata(&leaked));
    }
    for private in ["old-generation", "provider-part"] {
        assert!(has_private_mail_metadata(
            &json!({"records":[{"id":private}]})
        ));
    }
}

#[gpui::test]
async fn connected_mail_is_paginated_and_excludes_private_metadata(cx: &mut TestAppContext) {
    use bruhs_models::connections::ServiceProvider;
    let (w, cx) = fixture(cx);
    connect(&w, cx).await;
    for provider in [ServiceProvider::Gmail, ServiceProvider::Outlook] {
        let _server = w.update_in(cx, |w, _, cx| {
            let (client, server) = super::connected_inbox::bridge_mail_fixture(
                &cx.global::<super::DesktopState>().runtime,
                provider,
            );
            w.connected_inbox
                .update(cx, |view, _| view.set_test_client(client));
            w.mcp_bridge.control.grants.insert((Scope::Mail, false));
            server
        });
        for (read, count) in [
            (DesktopRead::Mailboxes { offset: 0 }, 1),
            (
                DesktopRead::MailThreads {
                    mailbox_id: "mailbox-a".into(),
                    query: "native".into(),
                    page: 0,
                },
                1,
            ),
            (
                DesktopRead::MailThreads {
                    mailbox_id: "mailbox-a".into(),
                    query: "Older saved body".into(),
                    page: 0,
                },
                0,
            ),
            (
                DesktopRead::MailMessages {
                    mailbox_id: "mailbox-a".into(),
                    thread_id: "thread-a".into(),
                    offset: 1,
                },
                1,
            ),
        ] {
            let result = call(&w, cx, BridgeRequest::DesktopRead { read }).await;
            let BridgeResponse::Ok(value) = result else {
                panic!("mail lookup failed: {result:?}")
            };
            assert_eq!(value["records"].as_array().unwrap().len(), count);
            assert!(!has_private_mail_metadata(&value));
        }
    }
}

#[gpui::test]
async fn undo_chat_restores_shelf_without_running_thread_hooks(cx: &mut TestAppContext) {
    let (w, cx) = fixture(cx);
    w.update_in(cx, |w, window, cx| {
        let mut thread = super::Workspace::create_thread_with_title(
            String::new(),
            String::new(),
            w.current_model.clone(),
            super::PermissionMode::Plan,
            "MCP fixture",
            window,
            cx,
        );
        thread.pinned = true;
        thread.pin_rank = Some(3);
        let id = thread.id.clone();
        w.threads.push(thread);
        w.unread_thread_ids.insert(id.clone());
        let before = w.shelf_snapshot(&id).unwrap();
        let change = Change::prepare(
            w,
            &DesktopAction::Complete {
                domain: AgentDomain::Chat,
                target_id: id.clone(),
                completed: true,
            },
            cx,
        )
        .unwrap()
        .unwrap();
        change.apply(w, false, cx).unwrap();
        assert!(w.shelf_snapshot(&id).unwrap().settled);
        assert!(!w.unread_thread_ids.contains(&id));
        change.apply(w, true, cx).unwrap();
        assert_eq!(w.shelf_snapshot(&id).unwrap(), before);
        assert!(w.unread_thread_ids.contains(&id));
    });
}

#[gpui::test]
async fn every_editable_local_record_round_trips_with_its_metadata(cx: &mut TestAppContext) {
    use bruhs_models::{
        CaptureKind, CaptureRecord, FinanceTransaction, InboxConversation, KnowledgeDocument,
        MeetingNote, PersonProfile, RelationshipItem, RelationshipItemKind, RelationshipProfile,
        WorkoutLog,
    };
    let (w, cx) = fixture(cx);
    w.update_in(cx, |w, _, cx| {
        let mut person = PersonProfile::new("Ada");
        person.id = "person".into();
        w.meetings_hub
            .update(cx, |hub, _| hub.people = vec![person.into()]);
        let mut profile = RelationshipProfile::new("person", 1);
        profile.add_item(
            RelationshipItem::new(RelationshipItemKind::Reminder, "Reminder", 2),
            2,
        );
        w.relationships = vec![profile];
        w.knowledge_documents = vec![KnowledgeDocument::new("Doc", "Notes", 1)];
        w.meeting_notes = vec![MeetingNote::new("Meeting".into(), "Agenda".into(), 1).unwrap()];
        w.captures = vec![CaptureRecord::new(CaptureKind::Note, "Original", 1).unwrap()];
        w.inbox_conversations = vec![InboxConversation::local_draft("Ada", "Hello", 1)];
        w.life_context.finance.transactions =
            vec![FinanceTransaction::manual("Shop", "Food", -700, 1).into()];
        w.life_context.health.workouts = vec![WorkoutLog::manual("Walk", 10, 1)];
        w.calendar_events = vec![super::DesktopCalendarEvent {
            id: "event".into(),
            title: "Event".into(),
            loaded_instants: Some((1, 2)),
            ..Default::default()
        }];
        let snapshot = |w: &super::Workspace| {
            serde_json::json!([
                w.relationships,
                w.knowledge_documents,
                w.meeting_notes,
                w.captures,
                w.inbox_conversations,
                w.life_context.finance.transactions,
                w.life_context.health.workouts,
                w.calendar_events
            ])
        };
        let original = snapshot(w);
        let cases = [
            (
                w.relationships[0].items[0].id.clone(),
                WorkflowOperation::CreatePersonReminder {
                    person_id: "person".into(),
                    person: "Ada".into(),
                    reminder: "Updated".into(),
                },
            ),
            (
                w.knowledge_documents[0].id.clone(),
                WorkflowOperation::CreateKnowledgeNote {
                    title: "Doc 2".into(),
                    body: "New".into(),
                },
            ),
            (
                w.meeting_notes[0].id.clone(),
                WorkflowOperation::CreateMeetingNote {
                    title: "Meeting 2".into(),
                    body: "New".into(),
                },
            ),
            (
                w.captures[0].id.clone(),
                WorkflowOperation::AddCapture {
                    content: "Updated".into(),
                },
            ),
            (
                w.inbox_conversations[0].id.clone(),
                WorkflowOperation::DraftInboxMessage {
                    recipient: "Ada".into(),
                    body: "Updated".into(),
                },
            ),
            (
                w.life_context.finance.transactions[0].id.clone(),
                WorkflowOperation::AddFinanceTransaction {
                    merchant: "Shop".into(),
                    category: "Groceries".into(),
                    amount_minor: -800,
                },
            ),
            (
                w.life_context.health.workouts[0].id.clone(),
                WorkflowOperation::LogWorkout {
                    activity: "Run".into(),
                    minutes: 25,
                },
            ),
            (
                "event".into(),
                WorkflowOperation::CreateCalendarEvent {
                    title: "Rescheduled".into(),
                    start_at_ms: 1000.,
                    end_at_ms: 2000.,
                },
            ),
        ];
        for (id, replacement) in cases {
            let domain = replacement.domain();
            for action in [
                DesktopAction::UpdateRecord {
                    target_id: id.clone(),
                    replacement,
                },
                DesktopAction::DeleteRecord {
                    target_id: id,
                    domain,
                },
            ] {
                action.validate().unwrap();
                let change = Change::prepare(w, &action, cx).unwrap().unwrap();
                change.apply(w, false, cx).unwrap();
                assert_ne!(snapshot(w), original);
                change.apply(w, true, cx).unwrap();
                assert_eq!(snapshot(w), original);
                assert_eq!(w.calendar_events[0].loaded_instants, Some((1, 2)));
            }
        }
    });
}
