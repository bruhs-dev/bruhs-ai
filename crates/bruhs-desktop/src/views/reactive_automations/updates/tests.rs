use super::{
    literal_markdown, new_arrival, unread_label, Editor, OutboxItem, OutboxKind,
    ReactiveAutomations,
};
use crate::theme;
use bruhs_models::{
    reactive::{
        AutomationSetup, BusyPolicy, EventSource, FollowUp, FollowUpStatus, MemoryEntry,
        MemoryKind, ReactiveAgent, ReactiveSnapshot, SourceKind, Subscription, SystemDelivery,
    },
    EpochMs,
};
use gpui::AppContext as _;

fn item(id: &str, read: bool) -> OutboxItem {
    OutboxItem {
        id: id.into(),
        agent_id: "agent".into(),
        run_id: "run".into(),
        kind: OutboxKind::Notify,
        title: id.into(),
        message: String::new(),
        created_at: EpochMs::UNIX_EPOCH,
        read_at: read.then_some(EpochMs::UNIX_EPOCH),
        resolved_at: None,
        answer: None,
        system: SystemDelivery::NotRequested,
        approval: None,
    }
}

#[test]
fn arrivals_skip_the_launch_baseline_and_report_only_new_unread_items() {
    let mut seen = None;
    let first = [item("waiting", false), item("old", true)];
    assert!(new_arrival(&mut seen, &first).is_none(), "baseline");
    assert!(new_arrival(&mut seen, &first).is_none(), "nothing new");
    let next = [
        item("newest", false),
        item("newer", false),
        item("waiting", false),
        item("read", true),
    ];
    assert_eq!(
        new_arrival(&mut seen, &next).map(|i| i.id.as_str()),
        Some("newest")
    );
    assert!(new_arrival(&mut seen, &next).is_none(), "each item once");
}

#[test]
fn agent_text_renders_literally_and_badge_labels_count_updates() {
    assert_eq!(
        literal_markdown("# Bill *due*\n  - pay $40"),
        "\\# Bill \\*due\\*\\\n\u{a0}\u{a0}\\- pay \\$40"
    );
    assert_eq!(unread_label("Agent workflows", 0), "Agent workflows");
    assert_eq!(
        unread_label("Agent workflows", 1),
        "Agent workflows, 1 unread update"
    );
    assert_eq!(
        unread_label("Agent workflows", 3),
        "Agent workflows, 3 unread updates"
    );
}

fn seeded() -> ReactiveSnapshot {
    let agent = ReactiveAgent {
        id: "agent-1".into(),
        name: "Bill assistant".into(),
        instructions: "Read bills.".into(),
        memory: String::new(),
        model: "claude-haiku-4-5".into(),
        project_path: "/tmp".into(),
        enabled: true,
    };
    let source = EventSource {
        id: "source-1".into(),
        name: "Mornings".into(),
        enabled: true,
        kind: SourceKind::Calendar {
            times: vec!["08:00".into()],
            weekdays: vec![1, 2, 3, 4, 5],
            time_zone: "UTC".into(),
        },
    };
    let subscription = Subscription {
        id: "sub-1".into(),
        source_id: source.id.clone(),
        agent_id: agent.id.clone(),
        instructions: "Check bills.".into(),
        enabled: true,
        auto_run: true,
        debounce_ms: 0,
        throttle_ms: 0,
        webhook_filters: Vec::new(),
        webhook_prompt: None,
        webhook_security: Default::default(),
        webhook_dedupe: Default::default(),
        task_title: None,
        task_conversation: Default::default(),
        task_checkout: Default::default(),
        on_busy: BusyPolicy::Restart,
    };
    let mut question = item("question-1", false);
    question.agent_id = agent.id.clone();
    question.kind = OutboxKind::Ask;
    question.title = "Pay the water bill?".into();
    question.message = "It is due Friday.\nAmount: $40".into();
    question.system = SystemDelivery::Failed {
        error: "Notification permission denied.".into(),
    };
    let mut done = item("update-1", true);
    done.resolved_at = Some(EpochMs::UNIX_EPOCH);
    ReactiveSnapshot {
        memories: vec![MemoryEntry {
            agent_id: agent.id.clone(),
            key: "payee".into(),
            kind: MemoryKind::Note,
            text: "Water bills go to City Utilities.".into(),
            updated_at: EpochMs::UNIX_EPOCH,
            run_id: Some("run-12345678".into()),
        }],
        follow_ups: vec![FollowUp {
            id: "follow-1".into(),
            agent_id: agent.id.clone(),
            key: "water-bill".into(),
            note: "Check it was paid.".into(),
            due_at: EpochMs::UNIX_EPOCH,
            status: FollowUpStatus::Pending,
            created_at: EpochMs::UNIX_EPOCH,
            run_id: None,
            auto_run: false,
            fired_run_id: None,
        }],
        agents: vec![agent],
        sources: vec![source],
        subscriptions: vec![subscription],
        outbox: vec![question, done],
        ..ReactiveSnapshot::default()
    }
}

#[gpui::test]
fn updates_render_at_the_top_with_reply_memory_and_follow_ups(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, _, cx| {
        panel.loaded = true;
        panel.set_snapshot(seeded(), cx);
        assert_eq!(panel.unread_count(), 1);
        cx.notify();
    });
    cx.run_until_parked();
    let updates = cx
        .debug_bounds("reactive-updates")
        .expect("updates section");
    let automation = cx
        .debug_bounds("reactive-New automation")
        .expect("automation header");
    assert!(
        updates.origin.y < automation.origin.y,
        "updates lead the panel"
    );
    assert!(cx.debug_bounds("reactive-update-question-1").is_some());
    assert!(cx.debug_bounds("reactive-update-update-1").is_some());
    for selector in [
        "reactive-Mark all read",
        "reactive-Mark read",
        "reactive-Dismiss",
        "reactive-Tidy memory",
        "reactive-Copy memory",
        "reactive-Edit",
        "reactive-Forget",
        "reactive-Cancel follow-up",
        "reactive-save-notifications",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    let reply = cx.debug_bounds("reactive-Reply").expect("reply");
    cx.simulate_click(reply.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("reactive-Send reply").is_some());
    panel.update_in(cx, |panel, _, _| {
        assert_eq!(
            panel.reply.as_ref().map(|(id, _)| id.as_str()),
            Some("question-1")
        );
        assert!(!panel.busy, "opening a reply sends nothing");
    });
    // An empty reply is never sent, whatever the click.
    let send = cx.debug_bounds("reactive-Send reply").expect("send reply");
    cx.simulate_click(send.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, _, _| {
        assert!(!panel.busy, "an empty reply sends nothing");
        assert!(panel.reply.is_some(), "the empty reply stays open");
    });
    // Notification switches show their state, not just their role.
    assert!(cx.debug_bounds("reactive-Updates-checked").is_none());
    let switch = cx.debug_bounds("reactive-Updates").expect("updates switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("reactive-Updates-checked").is_some());
    panel.update_in(cx, |panel, _, _| {
        let snapshot = panel.snapshot.as_ref().unwrap();
        let setup =
            AutomationSetup::from_subscription(snapshot, &snapshot.subscriptions[0]).unwrap();
        assert_eq!(setup.subscription.on_busy, BusyPolicy::Restart);
        assert!(!matches!(panel.editor, Some(Editor::Automation(_))));
    });
}
