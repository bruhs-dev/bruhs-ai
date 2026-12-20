//! Provider transport, conversation leases and event ordering for desktop chat.
pub mod restart;

use bruhs_core::{AgentTurn, OrchestratorEvent, QueryEvent, UsageInfo};
use bruhs_models::{ids::IdError, logic::attachments::UploadedFile};
use futures_util::StreamExt;
use std::sync::Arc;
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    task::JoinHandle,
};

#[derive(Clone, Debug)]
pub struct DesktopPermissionRequest {
    pub id: String,
    pub tool: String,
    pub input: serde_json::Value,
    pub can_answer: bool,
    pub ticket: Option<bruhs_core::agent::PermissionTicket>,
}

impl DesktopPermissionRequest {
    /// Respond once through the provider that raised this request. Only
    /// legacy and external provider events lack a local ticket.
    pub async fn respond(
        &self,
        app: &bruhs_core::AppState,
        approved: bool,
    ) -> Result<(), bruhs_core::agent::PermissionResolveError> {
        use bruhs_core::PermissionDecision;
        let decision = if approved {
            PermissionDecision::Allow
        } else {
            PermissionDecision::Deny {
                reason: Some("Denied by the user in bruhs-desktop".into()),
            }
        };
        match &self.ticket {
            Some(ticket) => {
                app.resolve_reviewed_permission(&self.id, ticket, decision)
                    .await
            }
            None => app.resolve_permission(&self.id, decision).await,
        }
    }
}

pub enum AgentUiEvent {
    SecretRequest(bruhs_models::secrets::SecretRequest),
    SecretResolved(String),
    /// The turn's agent asks about another thread; the workspace answers.
    ThreadRequest(bruhs_models::thread_link::ThreadRequest),
    Text(String),
    Thinking(String),
    ToolCall {
        id: String,
        tool: String,
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
    Usage(UsageInfo),
    ResponseMedia(std::collections::BTreeMap<String, String>),
    QuestionFiles(Vec<UploadedFile>),
    Result {
        result: String,
        duration_ms: u64,
        usage: UsageInfo,
    },
    PermissionRequest(DesktopPermissionRequest),
    PermissionCancelled(String),
    /// The provider announced the turn's session (`init`).
    Session(String),
    /// The saved session could not be resumed; the turn retries fresh.
    SessionRejected,
    QuotaBlocked(Option<i64>),
    Error(String),
    Done,
}

/// Combine adjacent deltas already in the channel without waiting for more.
/// Leave the first unlike event for the next update so tool byte offsets,
/// permission requests and terminal events retain their exact ordering.
pub fn queued_delta(
    mut event: AgentUiEvent,
    rx: &mut UnboundedReceiver<AgentUiEvent>,
    pending: &mut Option<AgentUiEvent>,
) -> AgentUiEvent {
    const MAX_EVENTS: usize = 64;
    const MAX_BYTES: usize = 64 * 1024;
    for _ in 1..MAX_EVENTS {
        match &event {
            AgentUiEvent::Text(s) | AgentUiEvent::Thinking(s) if s.len() < MAX_BYTES => {}
            _ => break,
        }
        let Ok(next) = rx.try_recv() else { break };
        match (&mut event, next) {
            (AgentUiEvent::Text(text), AgentUiEvent::Text(more))
            | (AgentUiEvent::Thinking(text), AgentUiEvent::Thinking(more))
                if text.len() + more.len() <= MAX_BYTES =>
            {
                text.push_str(&more)
            }
            (_, other) => {
                *pending = Some(other);
                break;
            }
        }
    }
    event
}

impl AgentUiEvent {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Done | Self::Error(_))
    }
}

pub fn desktop_permission_request_from_raw(
    value: &serde_json::Value,
) -> Option<DesktopPermissionRequest> {
    let payload =
        if value.get("type").and_then(serde_json::Value::as_str) == Some("permission_request") {
            value
        } else {
            value.get("data")?
        };
    if payload.get("type").and_then(serde_json::Value::as_str) != Some("permission_request") {
        return None;
    }

    let id = payload
        .get("id")
        .or_else(|| payload.get("request_id"))
        .and_then(serde_json::Value::as_str)?
        .to_string();
    let tool = payload
        .get("tool")
        .and_then(serde_json::Value::as_str)?
        .to_string();
    let input = payload.get("input").cloned().unwrap_or_default();

    Some(DesktopPermissionRequest {
        id,
        tool,
        input,
        can_answer: false,
        ticket: None,
    })
}

/// Run `turn` once `previous_turn` (already aborted) has unwound, so the
/// thread is free again, and forward its events to the chat view.
///
/// A turn that resumed a saved session and failed before the provider
/// announced one is retried once as a fresh session (the saved id is
/// stale: the CLI no longer has it), like the web's cold retry.
///
/// `retry_prompt` replaces the prompt on that retry: the new session has
/// none of the conversation, so it carries it.
pub async fn stream_agent_response(
    app: Arc<bruhs_core::AppState>,
    previous_turn: Option<JoinHandle<()>>,
    turn: Result<AgentTurn, IdError>,
    mut retry_prompt: Option<String>,
    required_session: Option<restart::Continuation>,
    run: restart::Run,
    tx: UnboundedSender<AgentUiEvent>,
) {
    if let Some(previous_turn) = previous_turn {
        let _ = previous_turn.await;
    }
    let mut turn = match turn {
        Ok(turn) => turn,
        Err(e) => {
            let _ = tx.send(AgentUiEvent::Error(format!("invalid thread id: {e}")));
            return;
        }
    };
    let resuming = required_session.is_some();
    if required_session.as_ref().is_some_and(|required| {
        turn.fresh_session || turn.session_id.as_ref() != Some(&required.session)
    }) {
        let _ = tx.send(AgentUiEvent::Error(
            "The interrupted session changed before it could resume.".into(),
        ));
        return;
    }
    let claim = required_session.and_then(|r| r.claim);
    let desktop_turn = match claim.map_or_else(
        || bruhs_core::reactive::desktop_turn_lock(&turn.thread_id),
        Ok,
    ) {
        Ok(lock) => Arc::new(lock),
        Err(error) => {
            let message = if error.kind() == std::io::ErrorKind::WouldBlock {
                "This conversation is running a turn in another process. Try again when it finishes.".to_owned()
            } else {
                format!("Could not open the conversation: {error}")
            };
            let _ = tx.send(AgentUiEvent::Error(message));
            return;
        }
    };
    if !run.attach(&desktop_turn) {
        return;
    }
    let mut cold_retried = false;
    loop {
        let resumed = turn.session_id.is_some() && !turn.fresh_session;
        let mut stream = match app.send_message(turn.clone()).await {
            Ok(stream) => stream,
            Err(error) => {
                let _ = tx.send(AgentUiEvent::Error(error.to_string()));
                return;
            }
        };
        let mut saw_session = false;
        let mut limited = false;
        let Some(message) =
            forward_turn_events(&mut stream, &tx, &mut saw_session, &mut limited, &run).await
        else {
            break;
        };
        if resumed && !resuming && !saw_session && !cold_retried && !limited {
            drop(stream);
            cold_retried = true;
            let _ = tx.send(AgentUiEvent::SessionRejected);
            turn = turn.fresh();
            if let Some(prompt) = retry_prompt.take() {
                turn.prompt = prompt;
            }
            continue;
        }
        run.retire();
        let _ = tx.send(AgentUiEvent::Error(message));
        return;
    }

    run.retire();
    let _ = tx.send(AgentUiEvent::Done);
}

fn quota_error(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "usage limit",
        "quota exceeded",
        "exceeded your quota",
        "rate limit",
        "rate_limit_exceeded",
    ]
    .iter()
    .any(|s| message.contains(s))
}

async fn forward_turn_events(
    stream: &mut bruhs_core::OrchestratorEventStream,
    tx: &UnboundedSender<AgentUiEvent>,
    saw_session: &mut bool,
    limited: &mut bool,
    run: &restart::Run,
) -> Option<String> {
    while let Some(event) = stream.next().await {
        match event {
            OrchestratorEvent::Query(QueryEvent::SecretRequest(request)) => {
                run.wait_for(&request.id);
                let _ = tx.send(AgentUiEvent::SecretRequest(request));
            }
            OrchestratorEvent::Query(QueryEvent::SecretResolved { id }) => {
                run.answered(&id);
                let _ = tx.send(AgentUiEvent::SecretResolved(id));
            }
            OrchestratorEvent::Query(QueryEvent::ThreadRequest(request)) => {
                let _ = tx.send(AgentUiEvent::ThreadRequest(request));
            }
            OrchestratorEvent::Query(QueryEvent::Text(text)) => {
                let _ = tx.send(AgentUiEvent::Text(text));
            }
            OrchestratorEvent::Query(QueryEvent::Thinking(text)) => {
                let _ = tx.send(AgentUiEvent::Thinking(text));
            }
            OrchestratorEvent::Query(QueryEvent::ToolCall { id, tool, input }) => {
                let _ = tx.send(AgentUiEvent::ToolCall { id, tool, input });
            }
            OrchestratorEvent::Query(QueryEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
            }) => {
                let _ = tx.send(AgentUiEvent::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                });
            }
            OrchestratorEvent::Query(QueryEvent::Usage(usage)) => {
                let _ = tx.send(AgentUiEvent::Usage(usage));
            }
            OrchestratorEvent::Query(QueryEvent::Result {
                result,
                duration_ms,
                usage,
                ..
            }) => {
                let _ = tx.send(AgentUiEvent::Result {
                    result,
                    duration_ms,
                    usage,
                });
            }
            OrchestratorEvent::Query(QueryEvent::Init { session_id, .. }) => {
                if !session_id.is_empty() {
                    *saw_session = true;
                    run.confirm(&session_id);
                    let _ = tx.send(AgentUiEvent::Session(session_id));
                }
            }
            OrchestratorEvent::ExecutionBudgetExceeded { seconds } => {
                return Some(bruhs_core::agent::execution_budget_message(seconds));
            }
            OrchestratorEvent::Query(QueryEvent::Error(message)) => {
                if !*limited && quota_error(&message) {
                    *limited = true;
                    let _ = tx.send(AgentUiEvent::QuotaBlocked(None));
                }
                return Some(message);
            }
            OrchestratorEvent::Query(QueryEvent::PermissionRequest {
                id,
                tool,
                input,
                can_answer,
                ticket,
                ..
            }) => {
                run.wait_for(&id);
                let _ = tx.send(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
                    id,
                    tool,
                    input,
                    can_answer,
                    ticket,
                }));
            }
            OrchestratorEvent::Query(QueryEvent::QuestionFiles(files)) => {
                let _ = tx.send(AgentUiEvent::QuestionFiles(files));
            }
            OrchestratorEvent::Query(QueryEvent::PermissionCancelled { id }) => {
                run.answered(&id);
                let _ = tx.send(AgentUiEvent::PermissionCancelled(id));
            }
            OrchestratorEvent::Query(QueryEvent::Raw(value)) => {
                if value["type"] == "rate_limit_event"
                    && value["rate_limit_info"]["status"] == "rejected"
                {
                    *limited = true;
                    let reset = value["rate_limit_info"]["resetsAt"]
                        .as_i64()
                        .and_then(|s| s.checked_mul(1000));
                    run.retire();
                    let _ = tx.send(AgentUiEvent::QuotaBlocked(reset));
                }
                if value.get("type").and_then(serde_json::Value::as_str) == Some("response_media") {
                    if let Some(bindings) = value
                        .get("bindings")
                        .cloned()
                        .and_then(|value| serde_json::from_value(value).ok())
                    {
                        let _ = tx.send(AgentUiEvent::ResponseMedia(bindings));
                    }
                }
                if let Some(request) = desktop_permission_request_from_raw(&value) {
                    run.wait_for(&request.id);
                    let _ = tx.send(AgentUiEvent::PermissionRequest(request));
                }
            }
            OrchestratorEvent::BackgroundTaskRegistered(task) => {
                if task.kind == bruhs_core::TaskKind::Shell {
                    let _ = tx.send(AgentUiEvent::ToolCall {
                        id: format!("background-{}", task.id),
                        tool: "Background task".to_string(),
                        input: serde_json::json!({
                            "command": task.label,
                        }),
                    });
                }
            }
        }
    }

    None
}

/// Read a local answer attachment on a blocking worker with the desktop upload limit.
pub fn read_question_file(path: &std::path::Path) -> Result<Arc<[u8]>, String> {
    use bruhs_models::logic::attachments::{COULD_NOT_READ, MAX_FILE_BYTES};
    use std::io::Read as _;
    let metadata = std::fs::metadata(path).map_err(|_| COULD_NOT_READ.to_string())?;
    if !metadata.is_file() {
        return Err("That path is not a file.".into());
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    bruhs_models::logic::attachments::admit(0, 0, &name, metadata.len()).map_err(str::to_owned)?;
    let file = std::fs::File::open(path).map_err(|_| COULD_NOT_READ.to_string())?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("That path is not a file.".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| COULD_NOT_READ.to_string())?;
    Ok(Arc::from(bytes))
}
