use bruhs_models::{logic::context_meter::ContextReading, mobile::*};
use bruhs_peel::companion::Inbox;

pub fn threads() -> Vec<MobileThread> {
    use MobileThreadState::{Idle, NeedsApproval, Running};
    let rows = [
        ("Atlas", "Build preview", Running, 80),
        ("Atlas", "Review café", NeedsApproval, 90),
        ("", "Collect feedback", Idle, 38),
        ("Garden", "Update the guide", Idle, 72),
        ("Garden", "Prepare release", Running, 25),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(i, (project, title, state, used))| MobileThread {
            context: Some(ContextReading { used, window: 100 }),
            last_turn: Some(MobileTurn::Finished),
            model: "claude-sonnet-4-6".to_owned(),
            branch: "main".to_owned(),
            id: format!("phone-{i}"),
            title: title.to_owned(),
            project: project.to_owned(),
            updated_at_ms: i64::try_from(i).expect("catalog length"),
            state,
            needs_answer: i == 3,
        })
        .collect()
}

pub fn history(thread: MobileThread) -> MobileThreadSnapshot {
    let message = |index, role: &str, text: &str| MobileMessage {
        index,
        role: role.to_owned(),
        text: text.to_owned(),
        byte_offset: 0,
        full_bytes: text.len(),
        at_ms: None,
        duration_ms: (role == "assistant").then_some(61_500),
        streaming: false,
        notice: None,
        reference: format!("{}-{index}", thread.id),
    };
    let messages = vec![
        message(0, "user", &format!("What changed in {}?", thread.title)),
        message(
            1,
            "assistant",
            "## Summary\n\nReviewed **café 👩🏽‍💻**.\n\n1. Check `preview`\n2. Read 日本語",
        ),
        message(2, "assistant", "See [details](https://example.org)"),
    ];
    MobileThreadSnapshot {
        thread,
        messages,
        model: String::new(),
        next_before: None,
        permission: None,
        question: None,
        queued_prompts: 0,
        laptop_action_required: false,
    }
}

pub fn sample() -> Inbox {
    Inbox::new(threads(), ["phone-0".into()].into())
        .expect("valid synthetic catalog")
        .with_reader(|id| {
            threads()
                .into_iter()
                .find(|thread| thread.id == id)
                .map(history)
        })
}
