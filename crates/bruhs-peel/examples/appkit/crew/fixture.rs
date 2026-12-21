use super::*;
use objc2_app_kit::NSButton;

pub(super) fn fixture() -> ReactiveSnapshot {
    let mut s = ReactiveSnapshot {
        protocol: bruhs_models::crew::CREW_PROTOCOL,
        ..Default::default()
    };
    for (id, name, job) in [
        (
            "ada",
            "Ada",
            "Summarize field notes and suggest next steps.",
        ),
        ("sol", "Sol", "Track the harvest calendar."),
    ] {
        s.agents.push(bruhs_models::reactive::ReactiveAgent {
            id: id.into(),
            name: name.into(),
            instructions: job.into(),
            model: bruhs_models::agent::AgentProvider::Claude
                .default_model()
                .expect("Claude model")
                .into(),
            project_path: String::new(),
            enabled: true,
            memory: "Talk to the orchard manager before setting dates.".into(),
        });
        s.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":id,"name":name,"look":{},"access":{"level":"ask"},"status":"asleep"})).expect("synthetic bruh"));
    }
    s.bruhs[0].unread = 137;
    s.bruhs[0].next_wake_ms = Some(bruhs_models::EpochMs::saturating_from_i64(
        1_800_000_000_000,
    ));
    s.bruhs[1].status = bruhs_models::crew::BruhStatus::Paused;
    s.rooms.push(serde_json::from_value(serde_json::json!({"room":{"id":"orchard","name":"Harvest","members":["ada","sol"],"lead":"ada"}})).expect("synthetic room"));
    s.proposals.push(serde_json::from_value(serde_json::json!({"id":"field-note","created_at":1,"status":"pending","change":{"type":"set_memory","agent_id":"ada","memory":"Check the weather before harvesting."}})).expect("synthetic proposal"));
    s
}

pub(super) fn add_questions(state: &mut ReactiveSnapshot) {
    for (i, name) in ["Answered", "Passed", "Apple 🍎", "Orange 🍊", "Private"]
        .into_iter()
        .enumerate()
    {
        let mut item: bruhs_models::reactive::OutboxItem =
            serde_json::from_value(serde_json::json!({
                "id":name, "agent_id":if i==4 {"sol"} else {"ada"}, "run_id":"task",
                "title":name, "message":"Which orchard?", "kind":"ask", "created_at":i+1
            }))
            .expect("synthetic question");
        if i < 2 {
            item.resolved_at = Some(bruhs_models::EpochMs::saturating_from_i64(5));
        }
        if i == 0 {
            item.answer = Some("East 日本語".into());
        }
        state.outbox.push(item);
    }
}

pub(super) fn restore(state: &mut ReactiveSnapshot) {
    state.outbox.clear();
    state.bruhs[0].computer = true;
}

pub(super) fn open_reply(view: &NSTextView) {
    let text = view.string().to_string();
    assert!(text.contains("You answered: East 日本語") && text.contains("Dismissed"));
    assert!(!text.contains("Private"));
    let button = view
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|v| v.downcast::<NSButton>().ok())
        .find(|b| {
            b.accessibilityLabel()
                .is_some_and(|l| l.to_string() == "Reply to Orange 🍊")
        })
        .expect("Orange reply action");
    assert!(view
        .accessibilityChildren()
        .is_some_and(|children| children.iter().any(|child| child
            .downcast_ref::<NSButton>()
            .is_some_and(|b| std::ptr::eq(b, &*button)))));
    let start = Instant::now();
    assert!(button.accessibilityPerformPress());
    eprintln!(
        "Crew question accessibility press took {:?}",
        start.elapsed()
    );
}
