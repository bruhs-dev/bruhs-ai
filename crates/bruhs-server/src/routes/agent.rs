use axum::{
    extract::{rejection::JsonRejection, State},
    response::IntoResponse,
    Json,
};
use bruhs_core::{write_paste_files, AgentTurn, AppState, OrchestratorEvent, QueryEvent};
use bruhs_models::agent::{ModelId, PermissionMode};
use bruhs_models::ids::ThreadId;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;

use crate::error::AppError;
use crate::routes::paths::{HomePath, HomePathError};
use crate::sse::{Event, KeepAlive, Sse};

/// `POST /api/agent`. Deserializing validates the thread id, the model id
/// and the permission mode, so a malformed one is a 400 before anything
/// runs; the project path must resolve inside the home directory.
#[derive(Deserialize)]
pub struct AgentRequest {
    pub prompt: String,
    /// Missing (a chat without a project) runs the turn in the home
    /// directory. Clients used to send `"."`, which resolved against the
    /// server's own working directory.
    #[serde(default)]
    pub project_path: Option<String>,
    pub thread_id: ThreadId,
    /// Missing means [`bruhs_models::agent::DEFAULT_AGENT_MODEL`].
    #[serde(default)]
    pub model: Option<ModelId>,
    /// Missing means [`PermissionMode::Default`] (ask first); an unknown
    /// value is rejected.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default)]
    pub interactive_questions: bool,
    /// Provider session to resume (from a previous turn's `init`/`result`).
    #[serde(default)]
    pub session_id: Option<String>,
    /// Forget the session this thread would resume and start a new one.
    #[serde(default)]
    pub fresh_session: bool,
    /// Pasted text written to temp files before the turn. The prompt names them.
    #[serde(default)]
    pub text_attachments: Vec<bruhs_models::logic::composer_text::TextAttachment>,
    /// Files already stored in the app's upload directory.
    #[serde(default)]
    pub file_attachments: Vec<bruhs_models::logic::attachments::UploadedFile>,
    /// Claude `--effort` or Codex `model_reasoning_effort`.
    /// Missing leaves the provider's configured default.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub kiro_selection: bruhs_models::agent_extensions::KiroSelection,
    /// Claude `--autocompact`. Missing omits the flag. Codex ignores it.
    #[serde(default)]
    pub autocompact: Option<String>,
    /// What the agent may do with other threads. Missing means list, read
    /// and message; an unknown value is rejected.
    #[serde(default)]
    pub thread_access: Option<bruhs_models::thread_link::ThreadAccess>,
    /// The thread's role instructions. Missing or blank adds nothing; text
    /// longer than a role may hold is rejected.
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub execution_timeout_seconds: Option<u64>,
}

/// Convert a `QueryEvent` into a `serde_json::Value`.
fn query_event_to_json(event: &QueryEvent) -> Value {
    match event {
        // The request's own fields, so none is left out by hand (a
        // `request_connection` needs its `connection`).
        QueryEvent::SecretRequest(request) => match serde_json::to_value(request) {
            Ok(Value::Object(mut fields)) => {
                fields.insert("type".into(), json!("secret_request"));
                Value::Object(fields)
            }
            _ => json!({"type": "secret_request", "id": request.id}),
        },
        QueryEvent::SecretResolved { id } => json!({"type": "secret_resolved", "id": id}),
        QueryEvent::ThreadRequest(request) => json!({
            "type": "thread_request",
            "id": request.id,
            "thread_id": request.thread_id,
            "operation": request.operation,
        }),
        QueryEvent::Init {
            session_id,
            model,
            tools,
            mcp_servers,
        } => json!({
            "type": "init",
            "session_id": session_id,
            "model": model,
            "tools": tools,
            "mcp_servers": mcp_servers,
        }),
        QueryEvent::Text(text) => json!({ "type": "text", "text": text }),
        QueryEvent::Thinking(text) => json!({ "type": "thinking", "thinking": text }),
        QueryEvent::ToolCall { id, tool, input } => json!({
            "type": "tool_call",
            "id": id,
            "tool": tool,
            "input": input,
        }),
        QueryEvent::ToolResult {
            tool_use_id,
            content,
            is_error,
        } => json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id,
            "content": content,
            "is_error": is_error,
        }),
        QueryEvent::Usage(usage) => json!({
            "type": "usage",
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "cache_read_input_tokens": usage.cache_read_input_tokens,
            "cache_creation_input_tokens": usage.cache_creation_input_tokens,
            "context_tokens": usage.context_tokens,
        }),
        QueryEvent::Result {
            result,
            session_id,
            duration_ms,
            usage,
            is_error,
        } => json!({
            "type": "result",
            "result": result,
            "session_id": session_id,
            "duration_ms": duration_ms,
            "usage": {
                "input_tokens": usage.input_tokens,
                "output_tokens": usage.output_tokens,
                "cache_read_input_tokens": usage.cache_read_input_tokens,
                "cache_creation_input_tokens": usage.cache_creation_input_tokens,
                "context_tokens": usage.context_tokens,
            },
            "is_error": is_error,
        }),
        QueryEvent::PermissionRequest {
            id,
            tool,
            input,
            tool_use_id,
            can_answer,
            ..
        } => json!({
            "type": "permission_request",
            "id": id,
            "tool": tool,
            "input": input,
            "tool_use_id": tool_use_id,
            "can_answer": can_answer,
            "can_attach": can_answer,
        }),
        QueryEvent::QuestionFiles(files) => json!({"type": "question_files", "files": files}),
        QueryEvent::PermissionCancelled { id } => json!({
            "type": "permission_cancelled",
            "id": id,
        }),
        QueryEvent::Error(msg) => json!({
            "type": "error",
            "message": msg,
        }),
        QueryEvent::Raw(value) => json!({
            "type": "raw",
            "data": value,
        }),
    }
}

/// Convert an `OrchestratorEvent` into a `serde_json::Value`.
fn orchestrator_event_to_json(event: &OrchestratorEvent) -> Value {
    match event {
        OrchestratorEvent::Query(query_event) => {
            let mut v = query_event_to_json(query_event);
            // Wrap with an envelope so the client knows this is a query event
            v["envelope"] = json!("query");
            v
        }
        OrchestratorEvent::ExecutionBudgetExceeded { seconds } => json!({
            "envelope":"query","type":"error","kind":"execution_budget_exceeded",
            "execution_timeout_seconds":seconds,"message":bruhs_core::agent::execution_budget_message(*seconds)
        }),
        OrchestratorEvent::BackgroundTaskRegistered(task) => {
            // BackgroundTask has Serialize
            json!({
                "envelope": "background_task_registered",
                "task": task,
            })
        }
    }
}

/// Where a turn runs: its project, or the home directory when it has none.
async fn turn_dir(
    project_path: Option<&str>,
    home: Option<&std::path::Path>,
) -> Result<HomePath, HomePathError> {
    // A worktree removed to free disk is checked out again before its path
    // is resolved, so the chat continues where it left off.
    if let Some(path) = project_path.filter(|path| !path.is_empty()) {
        bruhs_core::worktrees::restore_for_turn(std::path::Path::new(path))
            .await
            .map_err(HomePathError::WorktreeUnavailable)?;
    }
    HomePath::or_home_in(project_path, home).await
}

pub async fn post_agent(
    State(state): State<Arc<AppState>>,
    body: Result<Json<AgentRequest>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(|rejection| AppError::BadRequest(rejection.body_text()))?;
    if body
        .instructions
        .as_deref()
        .is_some_and(|text| text.chars().count() > bruhs_models::roles::MAX_INSTRUCTIONS_CHARS)
    {
        return Err(AppError::BadRequest(
            "role instructions are too long".into(),
        ));
    }
    bruhs_core::agent::validate_execution_budget(body.execution_timeout_seconds)?;
    crate::routes::uploads::reject_foreign_uploads(&body.file_attachments).await?;
    let project = turn_dir(
        body.project_path.as_deref(),
        std::env::home_dir().as_deref(),
    )
    .await?;
    let model = body.model.unwrap_or_else(ModelId::default_agent_model);
    // The same routing the pickers use, so the UI and the server agree on
    // which CLI serves a model.
    let provider = model.provider();
    let files = if body.text_attachments.is_empty() {
        Vec::new()
    } else {
        tokio::task::spawn_blocking(move || write_paste_files(&body.text_attachments))
            .await
            .map_err(|error| AppError::internal_in("pasted text writer failed", error))?
    };
    let prompt = bruhs_models::logic::composer_text::agent_prompt(&body.prompt, &files);
    let prompt =
        bruhs_models::logic::attachments::append_uploaded_files(&prompt, &body.file_attachments);
    let mut turn = AgentTurn::new(
        body.thread_id,
        prompt,
        project.as_path().to_string_lossy(),
        model.into_inner(),
        provider,
        body.permission_mode.unwrap_or_default(),
    )
    .interactive_questions(body.interactive_questions)
    .resume(body.session_id)
    .effort(body.effort.as_deref())
    .autocompact(body.autocompact.as_deref())
    .thread_access(body.thread_access.unwrap_or_default())
    .instructions(body.instructions)
    .execution_timeout_seconds(body.execution_timeout_seconds)
    // A chat with no project (life surfaces, meetings) runs in the home
    // directory and needs no coding plugins.
    .lean(project.is_home());
    turn.kiro_selection = body.kiro_selection;
    if body.fresh_session {
        turn = turn.fresh();
    }

    let event_stream = state.send_message(turn).await?;

    // Map each OrchestratorEvent into an SSE Event
    let sse_stream = event_stream.map(|orchestrator_event| {
        let json_str = orchestrator_event_to_json(&orchestrator_event).to_string();
        let sse_event = Event::default().data(json_str);
        Ok::<Event, Infallible>(sse_event)
    });

    // Idle proxies drop long agent turns without periodic bytes; the tasks
    // stream already keeps itself alive the same way.
    Ok(Sse::new(sse_stream).keep_alive(KeepAlive::default()))
}

/// `POST /api/agent/second-opinion`. Runs the other provider read-only on
/// the thread's last answer and returns its review. A failed review is a
/// 200 carrying `error`, so the client shows it like any other notice.
pub async fn post_second_opinion(
    body: Result<Json<bruhs_models::api::SecondOpinionRequest>, JsonRejection>,
) -> Result<impl IntoResponse, AppError> {
    let Json(body) = body.map_err(|rejection| AppError::BadRequest(rejection.body_text()))?;
    if body.answer.trim().is_empty() {
        return Err(AppError::BadRequest(
            "a second opinion needs an answer".into(),
        ));
    }
    let project = turn_dir(
        body.project_path.as_deref(),
        std::env::home_dir().as_deref(),
    )
    .await?;
    let reviewer = bruhs_models::logic::handoff::reviewer_for(body.thread_provider);
    // The other provider reviews; it cannot run this provider's models.
    if body
        .reviewer_model
        .as_ref()
        .is_some_and(|model| model.provider() != reviewer)
    {
        return Err(AppError::BadRequest(
            "the reviewer model belongs to the other provider".into(),
        ));
    }
    let result =
        bruhs_core::second_opinion::second_opinion(bruhs_core::second_opinion::ReviewRequest {
            thread_provider: body.thread_provider,
            project_path: project.as_path().to_string_lossy().into_owned(),
            task: body.task,
            answer: body.answer,
            focus: body.focus,
            reviewer_model: body
                .reviewer_model
                .map(bruhs_models::agent::ModelId::into_inner),
        })
        .await;
    Ok(Json(match result {
        Ok(review) => bruhs_models::api::SecondOpinionResponse {
            reviewer,
            review: review.text,
            error: None,
            usage: Some(bruhs_models::api::UsageInfo {
                input_tokens: review.usage.input_tokens,
                output_tokens: review.usage.output_tokens,
                cache_read_input_tokens: review.usage.cache_read_input_tokens,
                cache_creation_input_tokens: review.usage.cache_creation_input_tokens,
                context_tokens: review.usage.context_tokens,
            }),
        },
        Err(error) => bruhs_models::api::SecondOpinionResponse {
            reviewer,
            review: String::new(),
            error: Some(error.to_string()),
            usage: None,
        },
    }))
}

#[cfg(test)]
mod tests;
