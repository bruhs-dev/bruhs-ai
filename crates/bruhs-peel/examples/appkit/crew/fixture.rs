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

pub(super) fn type_replies(window: &objc2_app_kit::NSWindow, directory: &Path, host: &Host) {
    let field = |key| {
        control(window, key)
            .downcast::<NSTextView>()
            .expect("message")
    };
    for (key, text, label) in [
        ("crew-answer-0", "East", "Reply to Apple 🍎"),
        ("crew-answer-1", "West 🍊", "Reply to Orange 🍊"),
    ] {
        let editor = field(key);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*editor)
                .expect("reply field")
                .to_string(),
            label
        );
        editor.scrollRectToVisible(editor.bounds());
        assert!(window.makeFirstResponder(Some(&editor)));
        replace(&editor, text);
    }
    assert_eq!(field("crew-write").string().to_string(), MESSAGE);
    assert_eq!(field("crew-answer-0").string().to_string(), "East");
    assert_eq!(field("crew-answer-1").string().to_string(), "West 🍊");
    capture(window, directory, "questions-drafts");
    press(window, "crew-reply-1");
    let review = field("crew-review-text").string().to_string();
    assert!(review.contains("Orange 🍊") && review.contains("West 🍊") && !review.contains("East"));
    capture(window, directory, "question-confirm");
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert_eq!(field("crew-answer-1").string().to_string(), "West 🍊");
    host.saved.lock().expect("fixture state").outbox[1].created_at =
        bruhs_models::EpochMs::saturating_from_i64(6);
}

const HARVEST: &str = "🍊 **Harvest** is scheduled for Friday.\n\n- Check the `west` field\n- Read the [forecast](https://orchard.invalid/weather)\n\n<i>Next:</i> ![schedule](https://orchard.invalid/plan)";

pub(super) fn answers(agent: &str, state: &ReactiveSnapshot) -> Vec<ReactiveRun> {
    if agent != "ada" || !state.outbox.is_empty() {
        return Vec::new();
    }
    vec![serde_json::from_value(serde_json::json!({
        "id":"reply", "agent_id":"ada", "status":"completed", "trigger":{"type":"chat"},
        "prompt":"**Keep literal**", "thread_id":"t", "created_at":1, "updated_at":2,
        "not_before":1, "result": HARVEST
    }))
    .expect("synthetic answer")]
}

pub(super) fn room_answer() -> bruhs_models::crew::room::RoomMessage {
    serde_json::from_value(serde_json::json!({
        "id":"note", "room_id":"orchard","seq":1, "author":{"type":"bruh","agent_id":"sol"},
        "text":HARVEST,"created_at":1
    }))
    .expect("room note")
}

pub(super) fn check_answer(view: &NSTextView, direct: bool) {
    let text = view.string().to_string();
    assert!(
        text.contains("🍊 Harvest is scheduled for Friday."),
        "{text}"
    );
    assert!(
        text.contains("Next: schedule") && text.contains("Read the forecast"),
        "{text}"
    );
    assert!(!text.contains("orchard.invalid") && !text.contains("<i>"));
    assert_eq!(text.contains("**Keep literal**"), direct);
    let children = view.accessibilityChildren().expect("Crew document actions");
    for path in ["weather", "plan"] {
        let label = format!("Open https://orchard.invalid/{path}");
        let matches = children
            .iter()
            .filter_map(|c| c.downcast::<NSButton>().ok())
            .filter(|b| {
                b.accessibilityLabel()
                    .is_some_and(|name| name.to_string() == label)
            })
            .count();
        assert_eq!(matches, 1, "{label} in {text}");
    }
}

pub(super) fn capture_room(window: &objc2_app_kit::NSWindow, directory: &Path) {
    capture(window, directory, "room-answer");
    window.setContentSize(objc2_foundation::NSSize::new(680., 720.));
    window.displayIfNeeded();
    capture(window, directory, "room-answer-narrow");
    window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
    window.displayIfNeeded();
}
