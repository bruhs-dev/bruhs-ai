use super::*;
use std::sync::Arc;

fn deliver(ui: &mut Session<impl App>, log: &Log, event: Event) {
    log.borrow()[0].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn status(ui: &Session<impl App>) -> Option<String> {
    Some(ui.node("working-status")?.control.name().to_owned())
}

fn credential(calls: Arc<std::sync::atomic::AtomicUsize>) -> Secret {
    use bruhs_models::secrets::{SecretOperation, SecretRequest};
    Secret::new(
        SecretRequest {
            id: "credential".into(),
            thread_id: bruhs_models::ids::ThreadId::try_from(
                "00000000-0000-4000-8000-000000000001",
            )
            .unwrap(),
            operation: SecretOperation {
                name: "Deploy token".into(),
                reason: "Publish".into(),
                env_var: "DEPLOY_TOKEN".into(),
                command: vec!["deploy".into()],
            },
            cwd: "/tmp".into(),
            saved_available: false,
            storage_unavailable: false,
            connection: None,
            saved_source: None,
        },
        move |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::future::ready(SecretOutcome::Resolved)
        },
    )
}

#[test]
fn usage_limit_and_resolved_credentials_keep_the_turn_listening() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, Event::Text("Partial".into()));
    for event in [
        Event::Usage(bruhs_models::api::UsageInfo {
            input_tokens: 4,
            context_tokens: Some(40),
            ..Default::default()
        }),
        Event::Limited(Some(1_700_000_000_000)),
        Event::Limited(None),
        Event::SecretResolved("credential".into()),
        Event::Media(Default::default()),
    ] {
        deliver(&mut ui, &log, event);
        assert!(
            status(&ui).is_some_and(|s| s.starts_with("Working for ")),
            "{:?}",
            status(&ui)
        );
        assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
        assert!(!log.borrow()[0].borrow().dropped);
    }
    deliver(&mut ui, &log, Event::Text(" answer".into()));
    deliver(&mut ui, &log, Event::Done);
    assert!(reply(&ui).text().contains("Partial answer"));
    assert!(status(&ui).is_none());
}

#[test]
fn credential_request_stops_the_turn_and_holds_the_queue_without_answering() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (mut ui, log) = window();
    send(&mut ui, "Deploy");
    send(&mut ui, "queued");
    deliver(&mut ui, &log, Event::Secret(credential(calls.clone())));
    let text = reply(&ui).text();
    assert!(text.ends_with(secret::UNSUPPORTED), "{text}");
    assert!(!text.contains("full Bruhs desktop"));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
    assert_eq!(log.borrow().len(), 1);
    assert!(log.borrow()[0].borrow().dropped);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn question_files_list_under_the_reply_while_it_streams() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, Event::Text("Thanks".into()));
    deliver(
        &mut ui,
        &log,
        Event::Files(vec![UploadedFile {
            name: "receipt.pdf".into(),
            path: "/uploads/receipt.pdf".into(),
        }]),
    );
    let text = reply(&ui).text();
    let reply_at = text.rfind("Thanks").unwrap();
    let file_at = text.rfind("receipt.pdf").expect("question file");
    assert!(file_at < reply_at, "{text}");
    deliver(&mut ui, &log, Event::Done);
    assert!(reply(&ui).text().contains("receipt.pdf"));
}

#[test]
fn sidebar_completion_keeps_the_live_markdown_storage() {
    let (mut ui, log) = window();
    send(&mut ui, "Explain");
    let tx = log.borrow()[0].clone();
    let mut deliver = |event| {
        tx.borrow_mut().send(event);
        ui.poll_local(|| {});
        reply(&ui)
    };
    let start = deliver(Event::Text(
        "**intro**\n\n```rust\nlet a = 1;\n```\n\nTail".into(),
    ));
    let grown = deliver(Event::Text(" café".into()));
    assert_eq!(grown.appended_since(&start), Some(start.text().len()));
    let result = deliver(Event::Result {
        answer: String::new(),
        duration_ms: 123,
        usage: None,
    });
    let done = deliver(Event::Done);
    assert_eq!(
        done.appended_since(&grown),
        Some(grown.text().len()),
        "result and completion keep live text"
    );
    assert_eq!(result.appended_since(&grown), Some(grown.text().len()));
    assert!(start.text().ends_with("intro\n\nlet a = 1;\n\nTail"));
    assert!(done.text().ends_with("Tail café"));
}
