use super::*;

fn usage(input: u64, context: Option<u64>) -> UsageInfo {
    UsageInfo {
        input_tokens: input,
        output_tokens: 3,
        context_tokens: context,
        ..UsageInfo::default()
    }
}

fn reply(history: &History) -> &StoredMessage {
    &history.messages.last().expect("assistant reply").data
}

#[test]
fn turn_sum_keeps_the_last_reported_window() {
    let mut history = History::default();
    history.begin("question".into(), Vec::new());
    history.apply(Event::Usage(usage(10, Some(1_200))));
    history.apply(Event::Usage(usage(12, None)));
    assert_eq!(reply(&history).usage, Some(usage(12, Some(1_200))));
    history.apply(Event::Text("Answer".into()));
    history.apply(Event::Result {
        answer: "Answer".into(),
        duration_ms: 40,
        usage: Some(usage(22, None)),
    });
    assert_eq!(reply(&history).usage, Some(usage(22, Some(1_200))));
    history.apply(Event::Result {
        answer: "Answer".into(),
        duration_ms: 41,
        usage: None,
    });
    assert_eq!(reply(&history).usage, Some(usage(22, Some(1_200))));
    history.apply(Event::Usage(usage(5, Some(900))));
    assert_eq!(reply(&history).usage, Some(usage(5, Some(900))));
    history.finish(false, None);
    assert_eq!(reply(&history).duration_ms, Some(41));
    assert!(history.messages[0].usage.is_none());
}

#[test]
fn published_media_rewrites_the_streamed_answer_and_the_final_result() {
    let mut history = History::default();
    history.begin("chart".into(), Vec::new());
    history.apply(Event::Text("Here: ![Chart](output.png)\n\nTail".into()));
    history.snapshot(None);
    history.apply(Event::Media(
        [("output.png".into(), "/saved/chart.png".into())].into(),
    ));
    assert!(
        reply(&history).content.contains("(</saved/chart.png>)"),
        "{}",
        reply(&history).content
    );
    let mut fresh = History::default();
    fresh.begin("chart".into(), Vec::new());
    fresh.apply(Event::Text(reply(&history).content.clone()));
    assert_eq!(history.snapshot(None).text(), fresh.snapshot(None).text());
    history.apply(Event::Text(" ![Late](late.png)".into()));
    history.apply(Event::Media(
        [("late.png".into(), "/saved/late.png".into())].into(),
    ));
    history.apply(Event::Result {
        answer: String::new(),
        duration_ms: 5,
        usage: None,
    });
    let content = &reply(&history).content;
    assert!(content.contains("/saved/chart.png") && content.contains("/saved/late.png"));

    history.begin("again".into(), Vec::new());
    history.apply(Event::Result {
        answer: "Again ![Chart](output.png)".into(),
        duration_ms: 5,
        usage: None,
    });
    assert_eq!(reply(&history).content, "Again ![Chart](output.png)");
}

#[test]
fn result_fills_an_empty_answer_with_bound_media() {
    let mut history = History::default();
    history.begin("chart".into(), Vec::new());
    history.apply(Event::Media(
        [("output.png".into(), "/saved/chart.png".into())].into(),
    ));
    history.apply(Event::Result {
        answer: "![Chart](output.png)".into(),
        duration_ms: 5,
        usage: None,
    });
    assert!(reply(&history).content.contains("/saved/chart.png"));
}

#[test]
fn question_files_join_the_reply_and_show_by_name() {
    let mut history = History::default();
    history.begin("question".into(), Vec::new());
    history.apply(Event::Text("Thanks".into()));
    history.snapshot(None);
    history.apply(Event::Files(Vec::new()));
    history.apply(Event::Files(vec![UploadedFile {
        name: "notes 🍊.txt".into(),
        path: "/uploads/notes.txt".into(),
    }]));
    history.finish(false, None);
    assert_eq!(reply(&history).files.len(), 1);
    assert!(history.messages[0].files.is_empty());
    let text = history.snapshot(None).text();
    assert!(
        text.contains("notes 🍊.txt") && text.contains("Thanks"),
        "{text}"
    );
}

#[test]
fn usage_is_saved_only_when_present_and_old_messages_still_load() {
    let old: StoredMessage =
        serde_json::from_str(r#"{"role":"assistant","content":"Hi","duration_ms":null,"started_at_ms":null,"completed_at_ms":null,"error":null}"#)
            .expect("message without usage");
    assert!(old.usage.is_none());
    assert!(!serde_json::to_string(&old)
        .expect("serialize")
        .contains("usage"));
    let desktop: StoredMessage = serde_json::from_str(
        r#"{"role":"assistant","content":"Hi","usage":null,"duration_ms":null,"started_at_ms":null,"completed_at_ms":null,"error":null}"#,
    )
    .expect("desktop message with empty usage");
    assert!(desktop.usage.is_none());
    let saved = StoredMessage {
        usage: Some(usage(7, Some(70))),
        ..old
    };
    let json = serde_json::to_string(&saved).expect("serialize");
    let loaded: StoredMessage = serde_json::from_str(&json).expect("reload");
    assert_eq!(loaded.usage, Some(usage(7, Some(70))));
    let legacy: StoredMessage = serde_json::from_str(
        r#"{"role":"assistant","content":"Hi","usage":{"input_tokens":4,"cache_read_tokens":2},"duration_ms":null,"started_at_ms":null,"completed_at_ms":null,"error":null}"#,
    )
    .expect("older usage names");
    assert_eq!(legacy.usage.map(|u| u.cache_read_input_tokens), Some(2));
}
