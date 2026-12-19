use super::*;
use bruhs_desktop::turn::{restart, AgentUiEvent};
use bruhs_models::{ids::ThreadId, logic::attachments::UploadedFile, secrets::SecretOperation};
use bruhs_peel::chat::Turn;
use std::task::{Context, Poll, Waker};
use tokio::sync::mpsc;

const THREAD: &str = "00000000-0000-4000-8000-000000000001";

fn app(dir: &std::path::Path) -> Arc<bruhs_core::AppState> {
    use bruhs_core::google_calendar::{cursor::CalendarFiles, tokens::TokenStore};
    let calendar = bruhs_core::google_calendar::GoogleCalendarHandle::new(
        None,
        TokenStore::in_memory(),
        CalendarFiles::at(dir.join("calendar")),
    );
    Arc::new(
        bruhs_core::AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(bruhs_core::connections::Connections::in_memory())
            .google_calendar(Arc::new(calendar))
            .build(),
    )
}

fn turn(
    runtime: &tokio::runtime::Runtime,
    app: Arc<bruhs_core::AppState>,
) -> (ProviderTurn, mpsc::UnboundedSender<AgentUiEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let idle = runtime.spawn(std::future::pending::<()>());
    let turn = ProviderTurn {
        thread: Some(ThreadId::try_from(THREAD).expect("thread id")),
        runtime: runtime.handle().clone(),
        app,
        run: restart::Run::new(0),
        abort: idle.abort_handle(),
        rx,
        pending: None,
    };
    (turn, tx)
}

fn next(turn: &mut ProviderTurn) -> Event {
    let mut cx = Context::from_waker(Waker::noop());
    match turn.poll_event(&mut cx) {
        Poll::Ready(event) => event,
        Poll::Pending => panic!("no event was ready"),
    }
}

fn kind(event: &AgentUiEvent) -> &'static str {
    match event {
        AgentUiEvent::SecretRequest(_) => "secret",
        AgentUiEvent::SecretResolved(_) => "secret resolved",
        AgentUiEvent::ThreadRequest(_) => "threads",
        AgentUiEvent::Text(_) => "text",
        AgentUiEvent::Thinking(_) => "thinking",
        AgentUiEvent::ToolCall { .. } => "tool",
        AgentUiEvent::ToolResult { .. } => "output",
        AgentUiEvent::Usage(_) => "usage",
        AgentUiEvent::ResponseMedia(_) => "media",
        AgentUiEvent::QuestionFiles(_) => "files",
        AgentUiEvent::Result { .. } => "result",
        AgentUiEvent::PermissionRequest(_) => "permission",
        AgentUiEvent::PermissionCancelled(_) => "cancelled",
        AgentUiEvent::Session(_) => "session",
        AgentUiEvent::SessionRejected => "rejected",
        AgentUiEvent::QuotaBlocked(_) => "limited",
        AgentUiEvent::Error(_) => "failed",
        AgentUiEvent::Done => "done",
    }
}

fn secret_request() -> SecretRequest {
    SecretRequest {
        id: "credential".into(),
        thread_id: ThreadId::try_from(THREAD).expect("thread id"),
        operation: SecretOperation {
            name: "Deploy token".into(),
            reason: "Publish the site".into(),
            env_var: "DEPLOY_TOKEN".into(),
            command: vec!["deploy".into()],
        },
        cwd: "/tmp/project".into(),
        saved_available: false,
        storage_unavailable: false,
        connection: None,
        saved_source: None,
    }
}

fn request(tool: &str, input: serde_json::Value, can_answer: bool) -> AgentUiEvent {
    AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
        id: format!("{tool}-request"),
        tool: tool.into(),
        input,
        can_answer,
        ticket: None,
    })
}

fn samples() -> Vec<AgentUiEvent> {
    let question = serde_json::json!({"questions":[{"header":"Fruit","question":"Which fruit?","options":[{"label":"Pear"},{"label":"Plum"}]}]});
    vec![
        AgentUiEvent::SecretRequest(secret_request()),
        AgentUiEvent::SecretResolved("credential".into()),
        AgentUiEvent::ThreadRequest(bruhs_models::thread_link::ThreadRequest {
            id: "link".into(),
            thread_id: ThreadId::try_from(THREAD).expect("thread id"),
            operation: bruhs_models::thread_link::ThreadOperation::List,
        }),
        AgentUiEvent::Text("Answer".into()),
        AgentUiEvent::Thinking("Plan".into()),
        AgentUiEvent::ToolCall {
            id: "tool".into(),
            tool: "Bash".into(),
            input: serde_json::json!({"command":"ls"}),
        },
        AgentUiEvent::ToolResult {
            tool_use_id: "tool".into(),
            content: "ok".into(),
            is_error: false,
        },
        AgentUiEvent::Usage(bruhs_core::UsageInfo {
            input_tokens: 10,
            output_tokens: 2,
            cache_read_input_tokens: 3,
            cache_creation_input_tokens: 4,
            context_tokens: Some(17),
        }),
        AgentUiEvent::ResponseMedia([("chart.png".into(), "/media/chart.png".into())].into()),
        AgentUiEvent::QuestionFiles(vec![UploadedFile {
            name: "notes.txt".into(),
            path: "/uploads/notes.txt".into(),
        }]),
        AgentUiEvent::Result {
            result: "Answer".into(),
            duration_ms: 9,
            usage: bruhs_core::UsageInfo {
                input_tokens: 30,
                output_tokens: 6,
                ..Default::default()
            },
        },
        request("Read", serde_json::json!({"file_path":"a.txt"}), false),
        request("AskUserQuestion", question.clone(), true),
        request("Elicit", question, true),
        AgentUiEvent::PermissionCancelled("Read-request".into()),
        AgentUiEvent::Session("session".into()),
        AgentUiEvent::SessionRejected,
        AgentUiEvent::QuotaBlocked(Some(1_700_000_000_000)),
        AgentUiEvent::Error("Failed".into()),
        AgentUiEvent::Done,
    ]
}

#[test]
fn every_provider_event_reaches_the_conversation_without_a_desktop_fallback() {
    let dir = bruhs_os::temp::tempdir().expect("temp dir");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let (mut turn, tx) = turn(&runtime, app(dir.path()));
    let mut kinds = std::collections::BTreeSet::new();
    for sample in samples() {
        let name = kind(&sample);
        kinds.insert(name);
        tx.send(sample).expect("send sample");
        let event = next(&mut turn);
        let ok = match (name, &event) {
            ("secret", Event::Secret(secret)) => {
                secret.id() == "credential" && secret.request().operation.env_var == "DEPLOY_TOKEN"
            }
            ("secret resolved", Event::SecretResolved(id)) => id == "credential",
            ("threads", Event::Threads(_)) => true,
            ("text", Event::Text(text)) => text == "Answer",
            ("thinking", Event::Thinking(text)) => text == "Plan",
            ("tool", Event::Tool(call)) => call.id == "tool" && call.output.is_none(),
            ("output", Event::Output { id, text, error }) => id == "tool" && text == "ok" && !error,
            ("usage", Event::Usage(usage)) => {
                *usage
                    == bruhs_models::api::UsageInfo {
                        input_tokens: 10,
                        output_tokens: 2,
                        cache_read_input_tokens: 3,
                        cache_creation_input_tokens: 4,
                        context_tokens: Some(17),
                    }
            }
            ("media", Event::Media(bindings)) => {
                bindings.get("chart.png").map(String::as_str) == Some("/media/chart.png")
            }
            ("files", Event::Files(files)) => files.len() == 1 && files[0].name == "notes.txt",
            (
                "result",
                Event::Result {
                    answer,
                    duration_ms,
                    usage: Some(usage),
                },
            ) => {
                answer == "Answer"
                    && *duration_ms == 9
                    && usage.input_tokens == 30
                    && usage.context_tokens.is_none()
            }
            ("permission", Event::Permission(_)) => true,
            ("cancelled", Event::PermissionCancelled(id)) => id == "Read-request",
            ("session", Event::Session(Some(id))) => id == "session",
            ("rejected", Event::Session(None)) => true,
            ("limited", Event::Limited(reset)) => *reset == Some(1_700_000_000_000),
            ("failed", Event::Failed(message)) => message == "Failed",
            ("done", Event::Done) => true,
            _ => false,
        };
        assert!(ok, "{name} became an unexpected event");
    }
    assert_eq!(kinds.len(), 18, "a provider event has no sample: {kinds:?}");
}

#[test]
fn an_unreadable_question_offers_the_approval_card_and_a_missing_thread_stops() {
    let dir = bruhs_os::temp::tempdir().expect("temp dir");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let (mut turn, tx) = turn(&runtime, app(dir.path()));
    tx.send(request(
        "AskUserQuestion",
        serde_json::json!({"questions": []}),
        true,
    ))
    .expect("send");
    assert!(matches!(next(&mut turn), Event::Permission(_)));
    turn.thread = None;
    let question = serde_json::json!({"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]}]});
    tx.send(request("AskUserQuestion", question, true))
        .expect("send");
    assert!(
        matches!(next(&mut turn), Event::Blocked(message) if message == "This conversation could not be identified.")
    );
}

#[test]
fn a_credential_decision_for_a_finished_request_reads_as_resolved() {
    let dir = bruhs_os::temp::tempdir().expect("temp dir");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let (mut turn, tx) = turn(&runtime, app(dir.path()));
    tx.send(AgentUiEvent::SecretRequest(secret_request()))
        .expect("send");
    let Event::Secret(secret) = next(&mut turn) else {
        panic!("credential request was not offered")
    };
    let outcome = runtime.block_on(secret.deliver(bruhs_models::secrets::SecretDecision::Decline));
    assert_eq!(outcome, chat::SecretOutcome::Resolved);
}

#[test]
fn the_peel_card_answers_a_credential_request_through_the_secret_manager() {
    use peel::{Input, SecretText, Session};
    let dir = bruhs_os::temp::tempdir().expect("temp dir");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("runtime");
    let (turn, tx) = turn(&runtime, app(dir.path()));
    let pending = std::cell::RefCell::new(Some(turn));
    let model = chat::desktop("Example".into(), "codex/test".into(), move |_| {
        Box::new(pending.borrow_mut().take().expect("one turn")) as Box<dyn Turn>
    });
    let mut ui = Session::new(model, 1280., 740.);
    let wait = |ui: &mut Session<_>, ready: &dyn Fn(&Session<_>) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !ready(ui) {
            assert!(
                std::time::Instant::now() < deadline,
                "the card did not settle"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            ui.poll_local(|| {});
        }
    };
    assert!(ui.input("draft", Input::Edit("Deploy".into())));
    assert!(ui.input("send", Input::Activate));
    tx.send(AgentUiEvent::SecretRequest(secret_request()))
        .expect("send");
    wait(&mut ui, &|ui| ui.node("secret-title").is_some());
    assert_eq!(
        ui.node("secret-title").unwrap().control.name(),
        "Credential needed: Deploy token"
    );
    assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("value"))));
    assert!(ui.input("secret-once", Input::Activate));
    wait(&mut ui, &|ui| ui.node("secret-title").is_none());
    assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
    tx.send(AgentUiEvent::Done).expect("send");
    wait(&mut ui, &|ui| {
        ui.node("send").unwrap().control.name() != "Interrupt"
    });
}
