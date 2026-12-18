//! Runs agent turns through the user's selected agent runtime for a
//! thread, streams its events, tracks each thread's turn state and answers
//! the tool-permission prompts a Claude turn raises.

use crate::models::{BackgroundTask, TaskKind, TaskStatus};
use crate::registry::BackgroundTaskRegistry;
use bruhs_models::agent::{AgentProvider, PermissionMode};
#[cfg(test)]
use bruhs_models::crew::Gate;
use bruhs_models::crew::{effective_level, AccessLevel, BruhAccess};
use bruhs_models::ids::ThreadId;
use bruhs_models::thread_link::ThreadAccess;
use futures_core::Stream;
#[cfg(test)]
use providers::codex::{self as codex_sdk_rs, ApprovalPolicy, CodexAccess, SandboxMode};
use providers::{
    apply_claude_autocompact, apply_effort, apply_lean_context, apply_model_options,
    apply_workspace_trust, claude as claude_sdk_rs, requested_speed, restrict_bruh_turn,
    ProviderQueryOptions,
};
#[cfg(test)]
use providers::{
    apply_workspace_trust_flag, claude_permission_mode, claude_query_options, codex_access,
    lean_claude_settings, lean_codex, map_claude_event, map_codex_event, restrict_unattended,
    reviewer_settings, FORGE_HOSTS, PARENT_SESSION_ENV, UNATTENDED_READ_TOOLS,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use tokio::sync::{mpsc, oneshot, RwLock};

mod budget;
pub(crate) mod providers;
mod question_files;

#[cfg(test)]
pub(crate) use providers::hidden_folder_rules;
#[cfg(unix)]
pub(crate) use providers::ProcessGroup;
pub(crate) use providers::{
    claude_usage_metadata, opencode_executable, unattended_environment, unattended_shell_confined,
};
pub use providers::{
    claude_uses_api_key, health, writer_catalog, writer_catalog_for_project,
    writer_catalog_for_provider,
};

/// The models `provider`'s CLI reports for `project`, cached for a few
/// minutes. Runtimes that cannot list models return an empty list.
pub async fn list_runtime_models_for_project(
    provider: AgentProvider,
    project: &std::path::Path,
) -> bruhs_models::runtime_models::RuntimeModels {
    if let Err(error) =
        crate::agent_extensions::availability::require_enabled_for_project(provider, project)
    {
        return bruhs_models::runtime_models::RuntimeModels {
            models: Vec::new(),
            error: Some(error),
        };
    }
    providers::list_models(provider).await
}

// ---------------------------------------------------------------------------
// ThreadStatus
// ---------------------------------------------------------------------------

/// Whether a thread has a turn in flight. A thread is `Streaming` from the
/// moment [`AgentOrchestrator::send_message`] accepts a turn until the
/// provider finishes or the caller drops the turn's event stream, whichever
/// comes first; while it is `Streaming`, another send is refused with
/// [`SendMessageError::ThreadBusy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadStatus {
    Idle,
    Streaming,
}

// ---------------------------------------------------------------------------
// AgentTurn
// ---------------------------------------------------------------------------

/// One agent turn to run in a thread.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentTurn {
    pub thread_id: ThreadId,
    pub prompt: String,
    /// Working directory the provider CLI runs in.
    pub project_path: String,
    /// Model id passed to the provider CLI (`--model`).
    pub model: String,
    /// Which CLI runs the turn. The caller decides, normally with
    /// [`bruhs_models::agent::provider_for_model_id`]; core never infers it
    /// from the model name.
    pub provider: AgentProvider,
    pub permission_mode: PermissionMode,
    interactive_questions: bool,
    /// Provider session to resume, so earlier turns stay in the model's
    /// context. `None` resumes the session this thread's last turn with the
    /// same provider reported, if there was one.
    pub session_id: Option<String>,
    /// Drop the remembered session and start a new one. A rewind uses this
    /// so the removed turns are not resumed.
    pub fresh_session: bool,
    /// Claude `--effort` or Codex `model_reasoning_effort`. `None` keeps
    /// the provider's configured default.
    pub effort: Option<String>,
    pub model_options: bruhs_models::delivery::generation::GenerationOptions,
    pub kiro_selection: crate::agent_extensions::kiro::Selection,
    /// Claude `--autocompact`. `None` omits the flag. Codex ignores it.
    pub autocompact: Option<String>,
    /// Run with a lean context (see [`AgentTurn::lean`]).
    pub lean: bool,
    /// What the turn's agent may do with the app's other threads.
    pub thread_access: ThreadAccess,
    whiteboards_without_threads: bool,
    /// The thread's role instructions, added to its context like a meeting
    /// thread's. Keep them the same for a thread's whole life where
    /// possible: a changed prompt prefix misses the cache.
    pub instructions: Option<String>,
    /// Event handlers never inherit interactive integrations or elevated access.
    pub unattended: bool,
    /// Optional owner-chosen wall-clock budget for this complete turn.
    pub execution_timeout_seconds: Option<u64>,
    /// What an unattended turn may do, at the effective level for
    /// [`AgentTurn::provider`] (see [`AgentTurn::unattended_with`]).
    pub unattended_access: BruhAccess,
    /// The bruh tools this turn is offered on its workbench helper: its
    /// own browser and its app and mail tools (see
    /// [`AgentTurn::bruh_tools`]). Only unattended Claude turns at Ask or
    /// Full use them.
    pub bruh_tools: Option<crate::workbench_tools::BruhTools>,
    /// Folders an unattended Claude turn may never read or edit, in any
    /// tool or its sandboxed shell: the bruhs' browser profiles (see
    /// [`AgentTurn::hide_folders`]).
    pub hidden_folders: Vec<std::path::PathBuf>,
    /// The bruh has a vault key it may use, so an unattended Claude turn at
    /// Ask or Full gets the `request_secret` tool (see
    /// [`AgentTurn::bruh_secrets`]).
    pub bruh_secrets: bool,
}

impl AgentTurn {
    /// A turn that resumes this thread's last known session (see
    /// [`AgentTurn::session_id`]).
    pub fn new(
        thread_id: ThreadId,
        prompt: impl Into<String>,
        project_path: impl Into<String>,
        model: impl Into<String>,
        provider: AgentProvider,
        permission_mode: PermissionMode,
    ) -> Self {
        Self {
            thread_id,
            prompt: prompt.into(),
            project_path: project_path.into(),
            model: model.into(),
            provider,
            permission_mode,
            interactive_questions: false,
            session_id: None,
            fresh_session: false,
            effort: None,
            model_options: Default::default(),
            kiro_selection: Default::default(),
            autocompact: None,
            lean: false,
            thread_access: ThreadAccess::default(),
            whiteboards_without_threads: false,
            instructions: None,
            unattended: false,
            execution_timeout_seconds: None,
            unattended_access: BruhAccess::default(),
            bruh_tools: None,
            hidden_folders: Vec::new(),
            bruh_secrets: false,
        }
    }

    /// The caller can display and answer a structured question for this turn.
    pub fn interactive_questions(mut self, enabled: bool) -> Self {
        self.interactive_questions = enabled;
        self
    }

    /// Bound this turn without changing model, effort or provider permissions.
    /// Missing keeps the existing unlimited-duration behavior.
    pub fn execution_timeout_seconds(mut self, seconds: Option<u64>) -> Self {
        self.execution_timeout_seconds = seconds;
        self
    }

    /// The thread's role instructions. Blank text is dropped.
    pub fn instructions(mut self, instructions: Option<String>) -> Self {
        self.instructions = instructions
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        self
    }

    /// Restrict an event turn independently of the owner's interactive
    /// settings: read only (see [`AgentTurn::unattended_with`]).
    pub fn unattended(self) -> Self {
        self.unattended_with(BruhAccess::default())
    }

    /// Run an event turn at a bruh's access, independently of the owner's
    /// interactive settings: no thread or app tools, a lean context, and the
    /// effective level for this turn's provider (Codex can't ask, so Ask
    /// runs read only there). Read only plans, Ask asks before every change,
    /// Full edits its working folder without asking: Codex through its
    /// workspace-write sandbox, Claude in Default mode, so every edit still
    /// reaches the bruh's permission gate (which allows it inside the
    /// folder, symlinks resolved) instead of the CLI accepting it.
    pub fn unattended_with(mut self, access: BruhAccess) -> Self {
        let level = effective_level(access.level, self.provider);
        self.permission_mode = match level {
            AccessLevel::ReadOnly => PermissionMode::Plan,
            AccessLevel::Ask => PermissionMode::Default,
            AccessLevel::Full if self.provider == AgentProvider::Claude => PermissionMode::Default,
            AccessLevel::Full => PermissionMode::AcceptEdits,
        };
        self.unattended_access = BruhAccess { level, ..access };
        self.unattended = true;
        self.thread_access = ThreadAccess::Off;
        self.lean = true;
        self
    }

    /// Give an unattended turn its bruh's tools: the workbench helper bound
    /// to that bruh, offering its browser, app and mail tools as `tools`
    /// says, and nothing else. The caller decides each with the bruh's
    /// grants and level ([`bruhs_models::crew::computer_on`],
    /// [`bruhs_models::crew::apps_unavailable`]); only an unattended Claude
    /// turn at Ask or Full gets them (`bruh_tool_set`).
    pub fn bruh_tools(mut self, tools: Option<crate::workbench_tools::BruhTools>) -> Self {
        self.bruh_tools = tools;
        self
    }

    /// Keep an unattended Claude turn out of `folders` (absolute paths,
    /// `*` matching one name), whatever its access: Claude's deny rules
    /// cover its Read, Grep, Glob and edit tools, and its bash sandbox reads
    /// the same rules. Codex has no such rule.
    pub fn hide_folders(mut self, folders: Vec<std::path::PathBuf>) -> Self {
        self.hidden_folders = folders;
        self
    }

    /// Offer an unattended Claude turn at Ask or Full the bruh's vault keys
    /// through `request_secret` (D18): each use asks the owner, and only
    /// the approved command's environment gets the value. The caller
    /// decides with the bruh's usable keys; other turns ignore it.
    pub fn bruh_secrets(mut self, on: bool) -> Self {
        self.bruh_secrets = on;
        self
    }

    /// The user's setting for messages between threads.
    pub fn thread_access(mut self, access: ThreadAccess) -> Self {
        self.thread_access = access;
        self
    }

    /// Keep whiteboard tools available when collaboration with other threads is off.
    pub fn whiteboards_without_threads(mut self) -> Self {
        self.whiteboards_without_threads = true;
        self
    }

    /// Run a Claude turn without the user's settings files, and so without
    /// the coding plugins, skills and MCP servers they enable; claude.ai
    /// connectors still load. A new Codex session runs without plugins and
    /// the user's config otherwise intact; a resumed Codex session keeps
    /// what it started with (see `codex_lean`). For threads with no
    /// project. Keep it the same for a thread's whole life: a changed prompt
    /// prefix misses the cache. `BRUHS_FULL_CONTEXT=1` turns it off for
    /// Claude turns and new Codex sessions.
    pub fn lean(mut self, lean: bool) -> Self {
        self.lean =
            lean && lean_context_allowed(std::env::var(FULL_CONTEXT_OPT_OUT).ok().as_deref());
        self
    }

    /// Resume `session_id` (the client's copy) instead of the remembered one.
    pub fn resume(mut self, session_id: Option<String>) -> Self {
        self.session_id = session_id;
        self
    }

    /// Keep an effort level shared by Claude and current Codex reasoning
    /// models. Anything outside the app's effort list is dropped.
    pub fn effort(mut self, effort: Option<&str>) -> Self {
        self.effort = effort
            .and_then(bruhs_models::logic::run_place::claude_effort)
            .map(str::to_string);
        self
    }

    /// Keep a Claude auto-compact threshold. Anything outside the CLI range
    /// is dropped, and `None` omits the flag.
    pub fn autocompact(mut self, value: Option<&str>) -> Self {
        self.autocompact = bruhs_models::logic::compact::autocompact_flag(value);
        self
    }

    /// Start a new provider session. The remembered one is forgotten.
    pub fn fresh(mut self) -> Self {
        self.fresh_session = true;
        self.session_id = None;
        self
    }
}

/// Whether `turn` runs with the bruh's vault key tool and its broker: an
/// unattended Claude turn at Ask or Full whose bruh has a usable key. Codex
/// and every other runtime get nothing (D18).
pub(crate) fn bruh_secret_tools(turn: &AgentTurn) -> bool {
    turn.unattended
        && turn.bruh_secrets
        && turn.provider == AgentProvider::Claude
        && matches!(
            turn.unattended_access.level,
            AccessLevel::Ask | AccessLevel::Full
        )
}

/// The bruh tools `turn` runs with: an unattended Claude turn at Ask or
/// Full whose set offers at least one tool. Read only, Codex and every
/// other runtime, and attended turns, get none.
pub(crate) fn bruh_tool_set(turn: &AgentTurn) -> Option<crate::workbench_tools::BruhTools> {
    let usable = turn.unattended
        && turn.provider == AgentProvider::Claude
        && matches!(
            turn.unattended_access.level,
            AccessLevel::Ask | AccessLevel::Full
        );
    turn.bruh_tools
        .clone()
        .filter(|tools| usable && tools.any())
}

/// Why a turn was not started.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SendMessageError {
    #[error("{0}")]
    ProviderUnavailable(String),
    /// The turn's folder is a worktree bruhs removed, and checking its
    /// branch out again failed.
    #[error("{0}")]
    WorktreeUnavailable(String),
    /// The thread already has a turn in flight.
    #[error("thread {0} is already running a turn")]
    ThreadBusy(ThreadId),
    #[error("Choose a positive execution time budget within this host's timer range.")]
    InvalidExecutionBudget,
}

/// The user's answer to a tool-permission prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    /// Run the tool with the input the model proposed.
    Allow,
    /// Refuse; the model sees `reason` (or a generic refusal).
    Deny { reason: Option<String> },
}

// ---------------------------------------------------------------------------
// QueryEvent
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum QueryEvent {
    SecretRequest(bruhs_models::secrets::SecretRequest),
    SecretResolved {
        id: String,
    },
    /// The turn's agent asks about, or writes to, another thread. The app
    /// that owns the threads answers with
    /// [`crate::thread_link::ThreadLinks::resolve`].
    ThreadRequest(bruhs_models::thread_link::ThreadRequest),
    Init {
        session_id: String,
        model: Option<String>,
        tools: Vec<String>,
        mcp_servers: Vec<McpServerInfo>,
    },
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
    Result {
        result: String,
        session_id: String,
        duration_ms: u64,
        usage: UsageInfo,
        is_error: bool,
    },
    /// The provider is waiting for the user to allow or deny a tool call.
    /// Answer with [`AgentOrchestrator::resolve_permission`].
    PermissionRequest {
        id: String,
        tool: String,
        input: serde_json::Value,
        tool_use_id: Option<String>,
        can_answer: bool,
        ticket: Option<PermissionTicket>,
    },
    /// Files the user submitted with a question answer in this turn.
    QuestionFiles(Vec<bruhs_models::logic::attachments::UploadedFile>),
    /// The provider withdrew a pending permission request.
    PermissionCancelled {
        id: String,
    },
    Error(String),
    Raw(serde_json::Value),
}

/// Tokens a turn spent, plus how full the context window is.
///
/// The four counts are what was billed: per model request on a streaming
/// [`QueryEvent::Usage`], summed over the turn on [`QueryEvent::Result`].
/// `context_tokens` is the window after the latest request; a sum over
/// several requests is not a window size, so a `Result` leaves it `None`
/// and consumers keep the last value they saw.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageInfo {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerInfo {
    pub name: String,
    pub status: String,
}

// ---------------------------------------------------------------------------
// OrchestratorEvent
// ---------------------------------------------------------------------------

/// Wraps QueryEvent with bruhs-specific additions.
#[derive(Debug, Clone)]
pub enum OrchestratorEvent {
    /// A normalized event from the selected provider.
    Query(QueryEvent),
    /// A background task was registered in the registry.
    BackgroundTaskRegistered(BackgroundTask),
    /// Host deadline; never a synthetic provider completion or a quota reset.
    ExecutionBudgetExceeded { seconds: u64 },
}

// ---------------------------------------------------------------------------
// OrchestratorEventStream
// ---------------------------------------------------------------------------

/// The events of one turn. Dropping it abandons the turn: the provider CLI
/// is stopped and the thread becomes [`ThreadStatus::Idle`] at once.
pub struct OrchestratorEventStream {
    rx: mpsc::Receiver<OrchestratorEvent>,
    _secrets: crate::secrets::SecretGuard,
    _threads: crate::thread_link::ThreadScopeGuard,
    _turn: TurnGuard,
    budget_event: Option<oneshot::Receiver<OrchestratorEvent>>,
    finished: bool,
    pub(crate) scratch_lease: Option<std::fs::File>,
}

impl Stream for OrchestratorEventStream {
    type Item = OrchestratorEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let stream = self.as_mut().get_mut();
        budget::poll_next(
            &mut stream.rx,
            &mut stream.budget_event,
            &mut stream.finished,
            cx,
        )
    }
}

// ---------------------------------------------------------------------------
// ThreadSession
// ---------------------------------------------------------------------------

struct ThreadSession {
    process_id: Option<u32>,
    status: ThreadStatus,
    /// Number of the turn that set `status`; a guard from an older turn
    /// never touches a newer one.
    turn: u64,
    /// Last provider session seen for this thread, and which provider owns
    /// it; the `resume` fallback when the client does not send one.
    session: Option<(AgentProvider, String)>,
}

type Sessions = Arc<Mutex<HashMap<ThreadId, ThreadSession>>>;
type Steers = Arc<Mutex<HashMap<ThreadId, claude_sdk_rs::PermissionResponder>>>;

/// Short, I/O-free critical sections only, so a std mutex is fine here (and
/// lets [`TurnGuard`] release the thread from `Drop`).
fn lock_sessions(sessions: &Sessions) -> MutexGuard<'_, HashMap<ThreadId, ThreadSession>> {
    sessions.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Returns a thread to [`ThreadStatus::Idle`] when dropped, unless a newer
/// turn has started since. One guard lives in the producer task and one in
/// the consumer's stream, so the thread is released on every exit path:
/// the provider finishing or failing to start, the task panicking or being
/// cancelled, or the caller dropping the stream.
struct TurnGuard {
    sessions: Sessions,
    thread_id: ThreadId,
    turn: u64,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        let mut sessions = lock_sessions(&self.sessions);
        if let Some(session) = sessions.get_mut(&self.thread_id) {
            if session.turn == self.turn {
                session.status = ThreadStatus::Idle;
                session.process_id = None;
            }
        }
    }
}

/// The turn that owns a pending permission or a background task. Teardown
/// of an abandoned turn touches only what that turn created: the next turn
/// on the same thread may already be running when the old producer task
/// notices it was abandoned.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TurnOwner {
    thread_id: ThreadId,
    turn: u64,
}

/// Locally identifies one provider request. A provider can reuse its string
/// ID after cancellation or in a different turn. This identity never goes
/// onto the wire.
#[derive(Clone, Debug)]
pub struct PermissionTicket(Arc<()>);

/// A permission prompt the CLI is blocked on, keyed by its request id.
/// Generic over the responder only so tests can build one without a CLI.
struct PendingPermission<R = claude_sdk_rs::PermissionResponder> {
    owner: TurnOwner,
    ticket: PermissionTicket,
    input: serde_json::Value,
    can_answer: bool,
    question_files: Vec<question_files::QuestionFile>,
    events: mpsc::Sender<OrchestratorEvent>,
    responder: R,
}

type PermissionMap<R = claude_sdk_rs::PermissionResponder> = HashMap<String, PendingPermission<R>>;
type Permissions = Arc<RwLock<PermissionMap>>;

fn pending_question<'a, R>(
    requests: &'a PermissionMap<R>,
    thread: &ThreadId,
    request_id: &str,
    ticket: Option<&PermissionTicket>,
) -> Result<&'a PendingPermission<R>, PermissionResolveError> {
    requests
        .get(request_id)
        .filter(|r| {
            r.can_answer
                && &r.owner.thread_id == thread
                && ticket.is_none_or(|seen| Arc::ptr_eq(&seen.0, &r.ticket.0))
        })
        .ok_or(PermissionResolveError::UnknownRequest)
}

fn take_tool<R>(
    requests: &mut PermissionMap<R>,
    request_id: &str,
    ticket: Option<&PermissionTicket>,
) -> Result<PendingPermission<R>, PermissionResolveError> {
    let request = requests
        .get(request_id)
        .ok_or(PermissionResolveError::UnknownRequest)?;
    if ticket.is_some_and(|seen| !Arc::ptr_eq(&seen.0, &request.ticket.0)) {
        return Err(PermissionResolveError::UnknownRequest);
    }
    if request.can_answer {
        return Err(PermissionResolveError::Question(
            "Send an answer to this question.",
        ));
    }
    requests
        .remove(request_id)
        .ok_or(PermissionResolveError::UnknownRequest)
}

/// Drop the prompts `owner` raised: they can no longer be answered once its
/// CLI is gone. Prompts of a newer turn on the same thread are kept.
fn release_turn_permissions<R>(permissions: &mut PermissionMap<R>, owner: &TurnOwner) {
    permissions.retain(|_, pending| pending.owner != *owner);
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PermissionResolveError {
    /// No turn is waiting on a request with that id (already answered,
    /// cancelled, or the turn ended).
    #[error("no pending permission request with that id")]
    UnknownRequest,
    #[error("{0}")]
    Question(&'static str),
    /// The CLI's stdin was gone when the answer was written. The cause is
    /// in the message because HTTP callers only show `Display`.
    #[error("could not deliver the permission decision: {0}")]
    Transport(#[source] claude_sdk_rs::Error),
}

// ---------------------------------------------------------------------------
// AgentOrchestrator
// ---------------------------------------------------------------------------

pub struct AgentOrchestrator {
    secrets: crate::secrets::SecretManager,
    thread_links: crate::thread_link::ThreadLinks,
    registry: Arc<BackgroundTaskRegistry>,
    sessions: Sessions,
    permissions: Permissions,
    /// Claude stdin for the turn that is streaming. Cleared when that turn's
    /// stream ends, including when the caller drops it.
    steers: Steers,
}

/// Why a message could not be written into the running turn.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SteerError {
    /// No Claude turn is streaming for this thread.
    #[error("no live turn can take another message")]
    NoTurn,
    /// The CLI's stdin rejected the write.
    #[error("could not deliver the message: {0}")]
    Transport(String),
}

/// Reason the model sees when the user denies a tool without giving one.
const DEFAULT_DENY_REASON: &str = "Denied by user";

impl AgentOrchestrator {
    pub fn new(registry: Arc<BackgroundTaskRegistry>) -> Self {
        Self {
            secrets: crate::secrets::SecretManager::default(),
            thread_links: crate::thread_link::ThreadLinks::default(),
            registry,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            permissions: Arc::new(RwLock::new(HashMap::new())),
            steers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn secrets(&self) -> &crate::secrets::SecretManager {
        &self.secrets
    }

    /// Pending requests from turns about other threads.
    pub fn thread_links(&self) -> &crate::thread_link::ThreadLinks {
        &self.thread_links
    }

    pub(crate) fn with_connections(mut self, connections: crate::connections::Connections) -> Self {
        self.secrets = self.secrets.with_connections(connections);
        self
    }

    pub(crate) fn with_thread_waits(mut self, waits: bool) -> Self {
        self.thread_links = self.thread_links.with_waits(waits);
        self
    }

    pub(crate) fn with_secret_store(mut self, store: crate::secrets::SecretStore) -> Self {
        self.secrets = crate::secrets::SecretManager::new(store);
        self
    }

    pub(crate) fn with_one_password(mut self, one_password: crate::secrets::OnePassword) -> Self {
        self.secrets = self.secrets.with_one_password(one_password);
        self
    }

    /// Write `prompt` into the Claude turn that is streaming for `thread_id`.
    pub async fn steer(&self, thread_id: &ThreadId, prompt: &str) -> Result<(), SteerError> {
        let responder = self
            .steers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(thread_id)
            .cloned()
            .ok_or(SteerError::NoTurn)?;
        responder
            .push_user_message(prompt)
            .await
            .map_err(|error| SteerError::Transport(error.to_string()))
    }

    /// Answer a tool-permission prompt raised by a running Claude turn.
    /// Allowing re-sends the model's proposed input unchanged.
    pub async fn resolve_permission(
        &self,
        request_id: &str,
        decision: PermissionDecision,
    ) -> Result<(), PermissionResolveError> {
        if providers::resolve_permission(request_id, &decision) {
            return Ok(());
        }
        self.resolve_tool(request_id, None, decision).await
    }

    pub(crate) async fn resolve_tool(
        &self,
        request_id: &str,
        ticket: Option<&PermissionTicket>,
        decision: PermissionDecision,
    ) -> Result<(), PermissionResolveError> {
        let pending = take_tool(&mut *self.permissions.write().await, request_id, ticket)?;
        let decision = match decision {
            PermissionDecision::Allow => claude_sdk_rs::PermissionDecision::Allow {
                updated_input: Some(pending.input),
            },
            PermissionDecision::Deny { reason } => claude_sdk_rs::PermissionDecision::Deny {
                message: reason.unwrap_or_else(|| DEFAULT_DENY_REASON.to_string()),
            },
        };
        pending
            .responder
            .respond(request_id, decision)
            .await
            .map_err(PermissionResolveError::Transport)
    }

    /// Answer the exact structured question waiting on this thread's Claude turn.
    pub async fn answer_question(
        &self,
        thread_id: &ThreadId,
        request_id: &str,
        reply: bruhs_models::logic::user_question::QuestionReply,
    ) -> Result<(), PermissionResolveError> {
        self.answer_question_from(thread_id, request_id, reply, None, None)
            .await
    }

    pub(crate) async fn answer_question_from(
        &self,
        thread_id: &ThreadId,
        request_id: &str,
        reply: bruhs_models::logic::user_question::QuestionReply,
        device: Option<bruhs_models::Uuid>,
        ticket: Option<&PermissionTicket>,
    ) -> Result<(), PermissionResolveError> {
        use bruhs_models::logic::user_question::{answered_input, QuestionReply};
        use claude_sdk_rs::PermissionDecision::{Allow, Deny};

        let (mut pending, decision, selected) = {
            let mut requests = self.permissions.write().await;
            let request = pending_question(&requests, thread_id, request_id, ticket)?;
            let (decision, selected) = match reply {
                QuestionReply::Answer { answers } => {
                    let input = answered_input(&request.input, &answers, |question, ids| {
                        request.files_for(question, ids, device)
                    })
                    .map_err(PermissionResolveError::Question)?;
                    let selected = answers
                        .into_iter()
                        .flat_map(|answer| answer.attachments)
                        .collect::<Vec<_>>();
                    (
                        Allow {
                            updated_input: Some(input),
                        },
                        selected,
                    )
                }
                QuestionReply::Skip => (
                    Deny {
                        message: "Question skipped by user".into(),
                    },
                    Vec::new(),
                ),
            };
            let pending = requests
                .remove(request_id)
                .ok_or(PermissionResolveError::UnknownRequest)?;
            drop(requests);
            (pending, decision, selected)
        };
        if !selected.is_empty() {
            let files = pending.selected_files(&selected);
            // Publish before waking the provider, which can finish the turn
            // as soon as it accepts the answer. The transcript owns the files
            // once it can see them, even when the provider fails to continue.
            pending
                .events
                .send(OrchestratorEvent::Query(QueryEvent::QuestionFiles(files)))
                .await
                .map_err(|_| PermissionResolveError::UnknownRequest)?;
            pending.preserve_files(&selected);
        }
        pending
            .responder
            .respond(request_id, decision)
            .await
            .map_err(PermissionResolveError::Transport)?;
        Ok(())
    }

    /// Ids of permission prompts a thread is currently blocked on.
    pub async fn pending_permissions(&self, thread_id: &ThreadId) -> Vec<String> {
        let mut ids: Vec<String> = self
            .permissions
            .read()
            .await
            .iter()
            .filter(|(_, p)| &p.owner.thread_id == thread_id)
            .map(|(id, _)| id.clone())
            .collect();
        ids.extend(providers::pending_permissions(thread_id.as_str()));
        ids
    }

    /// Start `turn`: spawn its provider CLI and return the turn's events.
    /// `system_prompt` is the thread's extra context: appended to Claude
    /// Code's system prompt, and Codex's developer instructions.
    ///
    /// # Errors
    ///
    /// [`SendMessageError::ThreadBusy`] when the thread already has a turn
    /// in flight; nothing is started.
    ///
    /// # Panics
    ///
    /// Outside a tokio runtime, like `tokio::spawn` (the turn runs on a
    /// spawned task). [`crate::AppState::send_message`] is the async entry.
    pub fn send_message(
        &self,
        turn: AgentTurn,
        system_prompt: Option<&str>,
    ) -> Result<OrchestratorEventStream, SendMessageError> {
        let bruh_keys = bruh_secret_tools(&turn);
        let bruh_tools = bruh_tool_set(&turn);
        let AgentTurn {
            thread_id,
            prompt,
            project_path,
            model,
            provider,
            permission_mode,
            interactive_questions,
            session_id,
            fresh_session,
            model_options,
            kiro_selection,
            effort,
            autocompact,
            lean,
            thread_access,
            whiteboards_without_threads,
            instructions,
            unattended,
            execution_timeout_seconds,
            unattended_access,
            bruh_tools: _,
            hidden_folders,
            bruh_secrets: _,
        } = turn;
        crate::agent_extensions::availability::require_enabled_for_project(
            provider,
            project_path.as_ref(),
        )
        .map_err(SendMessageError::ProviderUnavailable)?;
        let deadline = budget::deadline(execution_timeout_seconds)?;
        // The thread's own context first (a meeting's transcript), then what
        // its role asks of it.
        let context = match (system_prompt, instructions.as_deref()) {
            (Some(prompt), Some(instructions)) => Some(format!("{prompt}\n\n{instructions}")),
            (Some(prompt), None) => Some(prompt.to_string()),
            (None, Some(instructions)) => Some(instructions.to_string()),
            (None, None) => None,
        };
        let system_prompt = context.as_deref();

        // Claim the thread and pick the session to resume, atomically.
        reconcile_prompt_completions(&self.registry, thread_id.as_str(), &prompt);
        let (turn_number, resume) = {
            let mut sessions = lock_sessions(&self.sessions);
            let session = sessions
                .entry(thread_id.clone())
                .or_insert_with(|| ThreadSession {
                    process_id: None,
                    status: ThreadStatus::Idle,
                    turn: 0,
                    session: None,
                });
            if session.status == ThreadStatus::Streaming {
                return Err(SendMessageError::ThreadBusy(thread_id));
            }
            session.status = ThreadStatus::Streaming;
            session.turn += 1;
            if fresh_session {
                session.session = None;
            }
            let remembered =
                (!fresh_session)
                    .then(|| {
                        session
                            .session
                            .as_ref()
                            .filter(|(owner, id)| {
                                *owner == provider && (provider != AgentProvider::Acp ||
                            bruhs_models::agent_extensions::acp_session_matches_model(id, &model))
                            })
                            .map(|(_, id)| id.clone())
                    })
                    .flatten();
            let claimed = (
                session.turn,
                session_to_resume(fresh_session, session_id, remembered),
            );
            drop(sessions);
            claimed
        };
        let guard = || TurnGuard {
            sessions: Arc::clone(&self.sessions),
            thread_id: thread_id.clone(),
            turn: turn_number,
        };
        let (consumer_guard, producer_guard) = (guard(), guard());

        let mut query_options = ProviderQueryOptions::for_turn(
            provider,
            &prompt,
            &project_path,
            &model,
            permission_mode,
            system_prompt,
            resume.as_deref(),
        );
        apply_effort(&mut query_options, effort.as_deref());
        query_options.select_kiro(kiro_selection);
        apply_claude_autocompact(&mut query_options, autocompact.as_deref());
        // A Codex session keeps the plugin setting it started with.
        let lean_file = crate::codex_lean::default_file();
        let lean = match provider {
            AgentProvider::Claude => lean,
            AgentProvider::Codex => {
                crate::codex_lean::turn_is_lean(lean_file.as_deref(), resume.as_deref(), lean)
            }
            _ => false,
        };
        let record_lean = (provider == AgentProvider::Codex && lean && resume.is_none())
            .then_some(lean_file)
            .flatten();
        apply_lean_context(&mut query_options, lean);
        apply_workspace_trust(&mut query_options, &project_path, unattended);
        apply_model_options(&mut query_options, &model_options);
        // Only an unattended turn gets a bruh's tools.
        let bruh_helper = if unattended {
            restrict_bruh_turn(
                &mut query_options,
                &unattended_access,
                bruh_tools.as_ref(),
                &hidden_folders,
                bruh_keys,
            )
        } else {
            None
        };

        let artifact_project = project_path.clone();
        let (tx, rx) = mpsc::channel::<OrchestratorEvent>(256);
        let secrets = self.secrets.turn(
            thread_id.clone(),
            project_path.into(),
            tx.clone(),
            unattended,
        );
        let broker_folder = self.secrets.broker_folder();
        let consumer_secrets = secrets.guard();
        let producer_secrets = secrets.guard();
        let threads = self.thread_links.turn(
            thread_id.clone(),
            &tx,
            permission_mode == PermissionMode::BypassPermissions,
        );
        let consumer_threads = threads.guard();
        let producer_threads = threads.guard();
        // A Plan turn changes nothing, and Codex cannot ask first, so both
        // only read threads; so does a turn the user limited to reading.
        let threads_read_only = thread_access == ThreadAccess::Read
            || permission_mode == PermissionMode::Plan
            || (!matches!(provider, AgentProvider::Claude | AgentProvider::Acp)
                && permission_mode == PermissionMode::Default);
        let turn = TurnContext {
            model,
            requested_speed: requested_speed(provider, &model_options),
            usage_receipt: bruhs_models::Uuid::new_v4().to_string(),
            media_project: artifact_project.clone(),
            response_text: Mutex::new(String::new()),
            _guard: producer_guard,
            tx,
            registry: Arc::clone(&self.registry),
            sessions: Arc::clone(&self.sessions),
            owner: TurnOwner {
                thread_id,
                turn: turn_number,
            },
            provider,
            tasks: Mutex::new(Vec::new()),
            tool_tasks: Mutex::new(HashMap::new()),
            status_checks: Mutex::new(std::collections::HashSet::new()),
            pending_commands: Mutex::new(HashMap::new()),
            task_status_checks: Mutex::new(HashMap::new()),
        };
        let permissions = Arc::clone(&self.permissions);
        let steers = Arc::clone(&self.steers);

        let (budget_sender, budget_event) = if deadline.is_some() {
            let (sender, receiver) = oneshot::channel();
            (Some(sender), Some(receiver))
        } else {
            (None, None)
        };
        let budget_owner = turn.owner.clone();
        let budget_permissions = Arc::clone(&permissions);
        tokio::spawn(async move {
            let work = async move {
                let _secrets = producer_secrets;
                let _threads = producer_threads;
                if let Some(Err(error)) = bruh_helper {
                    turn.send_start_error(bruhs_models::crew::bruh_tools_failed(
                        &error.to_string(),
                    ))
                    .await;
                    return;
                }
                if !unattended {
                    match crate::secret_sources::for_turn(provider, &turn.model).await {
                        Ok(vars) => query_options.apply_secret_env(vars),
                        Err(error) => {
                            turn.send_start_error(format!("Could not start the provider. {error}"))
                                .await;
                            return;
                        }
                    }
                }
                let app_tools = query_options.supports_mcp();
                // A bruh's broker starts after its tools server is in place,
                // and joins it (`configure_bruh`).
                let mut broker = match if bruh_keys || (!unattended && app_tools) {
                    secrets.start().await.map(Some)
                } else {
                    Ok(None)
                } {
                    Ok(broker) => broker,
                    Err(_) => {
                        turn.send_start_error(
                            "Could not start the private credential broker. Retry the turn.".into(),
                        )
                        .await;
                        return;
                    }
                };
                if bruh_keys {
                    let configured = match broker.as_mut() {
                        Some(broker) => broker_folder
                            .and_then(|folder| broker.configure_bruh(&mut query_options, &folder)),
                        None => Err(std::io::Error::other("no broker")),
                    };
                    if configured.is_err() {
                        turn.send_start_error(
                            "Could not configure private credential tools. Retry the turn.".into(),
                        )
                        .await;
                        return;
                    }
                } else if !unattended && permission_mode == PermissionMode::Plan {
                    crate::secrets::mcp::append_claude_instructions(&mut query_options);
                } else if broker
                    .as_ref()
                    .is_some_and(|broker| broker.configure(&mut query_options).is_err())
                {
                    turn.send_start_error(
                        "Could not configure private credential tools. Retry the turn.".into(),
                    )
                    .await;
                    return;
                }
                let whiteboards_only = thread_access == ThreadAccess::Off;
                let _thread_broker = if unattended
                    || !app_tools
                    || (whiteboards_only && !whiteboards_without_threads)
                {
                    None
                } else {
                    match threads.start(threads_read_only, whiteboards_only).await {
                        Ok(broker) => match broker.configure(&mut query_options) {
                            Ok(()) => Some(broker),
                            Err(error) => {
                                tracing::warn!("Thread tools could not be configured: {error}");
                                None
                            }
                        },
                        Err(error) => {
                            tracing::warn!("Thread broker could not start: {error}");
                            None
                        }
                    }
                };
                if let Err(error) = if unattended || !app_tools {
                    Ok(())
                } else {
                    crate::pith::configure_turn(&mut query_options).await
                } {
                    turn.send_start_error(format!("Could not connect Pith: {error}"))
                        .await;
                    return;
                }
                if !unattended && app_tools {
                    if let Err(error) = crate::website_reader::configure(&mut query_options) {
                        turn.send_start_error(format!(
                            "Could not configure website reading: {error}"
                        ))
                        .await;
                        return;
                    }
                    if let Err(error) =
                        crate::artifact_tools::configure(&mut query_options, &artifact_project)
                    {
                        turn.send_start_error(format!(
                            "Could not configure local artifact tools: {error}"
                        ))
                        .await;
                        return;
                    }
                    if let Err(error) =
                        crate::database_tools::configure(&mut query_options, &artifact_project)
                    {
                        turn.send_start_error(format!(
                            "Could not configure database tools: {error}"
                        ))
                        .await;
                        return;
                    }
                    if let Err(error) = crate::api_client_tools::configure(
                        &mut query_options,
                        &artifact_project,
                        turn.owner.thread_id.as_str(),
                        permission_mode != PermissionMode::Plan,
                    ) {
                        turn.send_start_error(format!(
                            "Could not configure API request tools: {error}"
                        ))
                        .await;
                        return;
                    }
                    if let Err(error) = crate::reactive_tools::configure(
                        &mut query_options,
                        permission_mode == PermissionMode::Plan,
                    ) {
                        turn.send_start_error(format!(
                            "Could not configure reactive automation tools: {error}"
                        ))
                        .await;
                        return;
                    }
                }
                if !unattended && app_tools {
                    if let Err(error) = crate::workbench_tools::configure(
                        &mut query_options,
                        &artifact_project,
                        turn.owner.thread_id.as_str(),
                        threads_read_only,
                        permission_mode,
                    ) {
                        turn.send_start_error(format!(
                            "Could not configure workbench tools: {error}"
                        ))
                        .await;
                        return;
                    }
                }
                query_options
                    .run_turn(
                        turn,
                        permissions,
                        steers,
                        interactive_questions && !unattended,
                        record_lean,
                    )
                    .await;
            };
            match deadline {
                None => work.await,
                Some((at, seconds)) => {
                    if tokio::time::timeout_at(at, work).await.is_err() {
                        // Dropping work stops the owned provider and brokers.
                        // This path releases only the expired turn's prompts.
                        release_turn_permissions(
                            &mut *budget_permissions.write().await,
                            &budget_owner,
                        );
                        if let Some(sender) = budget_sender {
                            let _ =
                                sender.send(OrchestratorEvent::ExecutionBudgetExceeded { seconds });
                        }
                    }
                }
            }
        });

        Ok(OrchestratorEventStream {
            scratch_lease: None,
            rx,
            _secrets: consumer_secrets,
            _threads: consumer_threads,
            _turn: consumer_guard,
            budget_event,
            finished: false,
        })
    }

    /// Active local CLI, identified by turn generation and host PID.
    pub fn thread_process(&self, thread_id: &ThreadId) -> Option<(u64, u32)> {
        let sessions = lock_sessions(&self.sessions);
        let result = sessions
            .get(thread_id)
            .and_then(|session| Some((session.turn, session.process_id?)));
        drop(sessions);
        result
    }

    /// Whether `thread_id` has a turn in flight.
    pub fn thread_status(&self, thread_id: &ThreadId) -> ThreadStatus {
        lock_sessions(&self.sessions)
            .get(thread_id)
            .map_or(ThreadStatus::Idle, |s| s.status)
    }
}

/// Pending command call waiting for its `ToolResult` to see whether it spilled
/// into an asynchronous background task.
struct PendingCommand {
    label: String,
    command: String,
    is_daemon: bool,
    registered_task_id: Option<String>,
}

/// What a producer task needs to forward one turn's events.
struct TurnContext {
    model: String,
    requested_speed: bruhs_models::agent_extensions::UsageSpeed,
    usage_receipt: String,
    media_project: String,
    response_text: Mutex<String>,
    /// Declared before `tx`: by the time the caller's
    /// stream reports its end, the thread is already idle.
    _guard: TurnGuard,
    tx: mpsc::Sender<OrchestratorEvent>,
    registry: Arc<BackgroundTaskRegistry>,
    sessions: Sessions,
    owner: TurnOwner,
    provider: AgentProvider,
    /// Ids of the background tasks this turn registered; only these are
    /// settled when the turn ends.
    tasks: Mutex<Vec<String>>,
    /// Maps a tool call id to the background/subagent/swarm task ids it started.
    tool_tasks: Mutex<HashMap<String, Vec<String>>>,
    /// Tool call ids for `swarm` `status` queries, reconciled on `ToolResult`.
    status_checks: Mutex<std::collections::HashSet<String>>,
    /// Active `run_command` calls waiting to see if they backgrounded on `ToolResult`.
    pending_commands: Mutex<HashMap<String, PendingCommand>>,
    /// Tool call ids for `manage_task` `status` checks (`tool_call_id -> external_task_id`).
    task_status_checks: Mutex<HashMap<String, String>>,
}

/// `fresh` forgets the remembered session. Otherwise the client's id wins,
/// and a missing id resumes `remembered`.
fn session_to_resume(
    fresh: bool,
    requested: Option<String>,
    remembered: Option<String>,
) -> Option<String> {
    if fresh {
        None
    } else {
        requested.or(remembered)
    }
}

/// Apply an explicit effort without replacing the user's configured default
/// when the app did not select one. Other providers keep their own controls.
const FULL_CONTEXT_OPT_OUT: &str = "BRUHS_FULL_CONTEXT";

/// Whether lean turns are allowed, given `BRUHS_FULL_CONTEXT`'s value.
fn lean_context_allowed(opt_out: Option<&str>) -> bool {
    opt_out != Some("1")
}

impl Drop for TurnContext {
    fn drop(&mut self) {
        // Explicit finish drains this list. Cancellation or a host deadline
        // reaches this guard with the remaining turn-owned tasks still present.
        self.finish(false);
    }
}

pub fn validate_execution_budget(seconds: Option<u64>) -> Result<(), SendMessageError> {
    budget::deadline(seconds).map(|_| ())
}

pub fn execution_budget_message(seconds: u64) -> String {
    format!("The owner-set {seconds} second execution budget was reached. This run stopped without a completion result. Files and partial output remain available; inspect them before continuing. Final usage may be unavailable.")
}

impl TurnContext {
    fn register_process(&self, pid: Option<u32>) {
        if let Some(session) = lock_sessions(&self.sessions).get_mut(&self.owner.thread_id) {
            if session.turn == self.owner.turn && session.status == ThreadStatus::Streaming {
                session.process_id = pid;
            }
        }
    }

    /// Report that the provider CLI could not be started.
    async fn send_start_error(&self, message: String) {
        // Best effort: if the caller already dropped the stream there is
        // nobody left to tell.
        let _ = self
            .tx
            .send(OrchestratorEvent::Query(QueryEvent::Error(message)))
            .await;
    }

    /// Record the provider session id announced by `init`/`result` so a
    /// later turn on this thread can resume even if the client lost its copy.
    /// An abandoned turn never overwrites what a newer turn recorded.
    fn remember_session(&self, event: &QueryEvent) {
        let id = match event {
            QueryEvent::Init { session_id, .. } | QueryEvent::Result { session_id, .. }
                if !session_id.is_empty() =>
            {
                session_id.clone()
            }
            _ => return,
        };
        if let Some(session) = lock_sessions(&self.sessions).get_mut(&self.owner.thread_id) {
            if session.turn == self.owner.turn {
                session.session = Some((self.provider, id));
            }
        }
    }

    async fn record_usage(
        &self,
        usage: &UsageInfo,
        session_id: Option<&str>,
        cli_cost_usd: Option<f64>,
    ) {
        if cfg!(test)
            || (cli_cost_usd.is_none()
                && usage.input_tokens == 0
                && usage.output_tokens == 0
                && usage.cache_read_input_tokens == 0
                && usage.cache_creation_input_tokens == 0)
        {
            return;
        }
        let record = bruhs_models::agent_extensions::UsageRecord {
            id: self.usage_receipt.clone(),
            thread_id: self.owner.thread_id.as_str().into(),
            session_id: session_id.filter(|id| !id.is_empty()).map(str::to_owned),
            model: self.model.clone(),
            project: self.media_project.clone(),
            at: bruhs_time::Timestamp::now().as_secs(),
            input: usage.input_tokens,
            output: usage.output_tokens,
            cache_read: usage.cache_read_input_tokens,
            cache_write: usage.cache_creation_input_tokens,
            requested_speed: self.requested_speed,
            cli_cost_usd,
        };
        let saved = tokio::task::spawn_blocking(move || {
            crate::agent_extensions::record_at(&crate::agent_extensions::directory()?, record)
        })
        .await;
        if !matches!(saved, Ok(Ok(()))) {
            tracing::warn!(?saved, "Could not persist reported turn usage");
        }
    }

    /// Send `event` (and any background task it starts) to the caller.
    /// False when the caller has dropped the stream.
    async fn forward(&self, mut event: QueryEvent) -> bool {
        if let QueryEvent::Result {
            usage, session_id, ..
        } = &event
        {
            // Native runtimes retain reported usage independently of process
            // success. Their later completion must not record it twice.
            if !matches!(self.provider, AgentProvider::Claude | AgentProvider::Codex) {
                self.record_usage(usage, Some(session_id), None).await;
            }
        }
        if !cfg!(test) {
            if let QueryEvent::Raw(raw) = &event {
                if raw["type"] == "rate_limit_event" {
                    let raw = raw.clone();
                    let saved = tokio::task::spawn_blocking(move || {
                        crate::agent_extensions::record_claude_limit(&raw)
                    })
                    .await;
                    if !matches!(saved, Ok(Ok(()))) {
                        tracing::warn!(?saved, "Could not persist reported quota metadata");
                    }
                }
            }
        }
        match &event {
            QueryEvent::Text(text) => self
                .response_text
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_str(text),
            QueryEvent::Result { .. } | QueryEvent::Error(_) => {
                let mut text = std::mem::take(
                    &mut *self
                        .response_text
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner),
                );
                if text.is_empty() {
                    if let QueryEvent::Result { result, .. } = &event {
                        text.clone_from(result)
                    }
                }
                if !text.is_empty() {
                    let project = self.media_project.clone();
                    // Capture valid local media before publishing completion,
                    // including replies in background or unopened threads.
                    let result = tokio::task::spawn_blocking(move || {
                        crate::rich_responses::capture_turn_media(&text, &project)
                    })
                    .await;
                    match result {
                        Ok((bindings, errors)) => {
                            if let QueryEvent::Result { result, .. } = &mut event {
                                *result =
                                    bruhs_models::logic::rich_response::rewrite_response_media(
                                        result, &bindings,
                                    );
                            }
                            if !bindings.is_empty() && self.tx.send(OrchestratorEvent::Query(QueryEvent::Raw(serde_json::json!({"type":"response_media","bindings":bindings})))).await.is_err(){return false}
                            for error in errors {
                                tracing::warn!(%error,"could not retain response media")
                            }
                        }
                        Err(error) => {
                            tracing::warn!(%error,"response media capture worker stopped")
                        }
                    }
                }
            }
            QueryEvent::ToolCall { .. } | QueryEvent::ToolResult { .. } => {
                self.response_text
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push_str("\n\n");
            }
            _ => {}
        }
        for task in self.reconcile_background_tasks(&event) {
            self.tasks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(task.id.clone());
            if self
                .tx
                .send(OrchestratorEvent::BackgroundTaskRegistered(task))
                .await
                .is_err()
            {
                return false;
            }
        }
        self.tx.send(OrchestratorEvent::Query(event)).await.is_ok()
    }

    /// Track background shells, subagents, teamwork/swarm workers, and
    /// delegated background agents from tool calls and results.
    fn reconcile_background_tasks(&self, event: &QueryEvent) -> Vec<BackgroundTask> {
        let thread_id = self.owner.thread_id.as_str();
        match event {
            QueryEvent::ToolCall { id, tool, input } => {
                let mut created = Vec::new();
                match tool.as_str() {
                    "Bash" => {
                        if input
                            .get("run_in_background")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                        {
                            let label = input
                                .get("command")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("background task")
                                .to_string();
                            let mut meta = input.clone();
                            if !meta.is_object() {
                                meta = serde_json::json!({});
                            }
                            meta["persists_after_turn"] = serde_json::json!(true);
                            meta["tool_call_id"] = serde_json::json!(id);
                            created.push(self.registry.register(
                                thread_id,
                                TaskKind::Shell,
                                label,
                                meta,
                            ));
                        }
                    }
                    "run_command" => {
                        let is_daemon = input
                            .get("IsDaemon")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let wait_ms = input
                            .get("WaitMsBeforeAsync")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(5_000);
                        let command = input
                            .get("CommandLine")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let label = input
                            .get("toolSummary")
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| (!command.is_empty()).then_some(command.as_str()))
                            .unwrap_or("background command")
                            .to_string();
                        let mut registered_task_id = None;
                        if !is_daemon && wait_ms <= 500 {
                            let mut meta = input.clone();
                            if !meta.is_object() {
                                meta = serde_json::json!({});
                            }
                            meta["tool_call_id"] = serde_json::json!(id);
                            let task = self.registry.register(
                                thread_id,
                                TaskKind::Shell,
                                label.clone(),
                                meta,
                            );
                            registered_task_id = Some(task.id.clone());
                            created.push(task);
                        }
                        self.pending_commands
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(
                                id.clone(),
                                PendingCommand {
                                    label,
                                    command,
                                    is_daemon,
                                    registered_task_id,
                                },
                            );
                    }
                    "manage_task" => {
                        match input.get("Action").and_then(serde_json::Value::as_str) {
                            Some("kill") => {
                                if let Some(ext_id) =
                                    input.get("TaskId").and_then(serde_json::Value::as_str)
                                {
                                    for task_id in self.registry.find_running_by_meta(
                                        thread_id,
                                        "external_task_id",
                                        ext_id,
                                    ) {
                                        self.registry.complete_task(
                                            &task_id,
                                            TaskStatus::Killed,
                                            None,
                                            Some("Background task killed."),
                                        );
                                    }
                                }
                            }
                            Some("status") => {
                                if let Some(ext_id) =
                                    input.get("TaskId").and_then(serde_json::Value::as_str)
                                {
                                    self.task_status_checks
                                        .lock()
                                        .unwrap_or_else(PoisonError::into_inner)
                                        .insert(id.clone(), ext_id.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                    "schedule" => {
                        let is_daemon = input
                            .get("IsDaemon")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        if !is_daemon && input.get("DurationSeconds").is_some() {
                            let prompt = input
                                .get("Prompt")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("Scheduled timer");
                            let label: String = prompt.chars().take(72).collect();
                            let meta = serde_json::json!({
                                "tool": "schedule",
                                "tool_call_id": id,
                                "role": "timer",
                                "persists_after_turn": true,
                            });
                            let task = self.registry.register(
                                thread_id,
                                TaskKind::BackgroundAgent,
                                label,
                                meta,
                            );
                            self.registry.append_log(&task.id, prompt);
                            created.push(task);
                        }
                    }
                    "Task" | "Agent" => {
                        let async_bg = input
                            .get("run_in_background")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let kind = if async_bg {
                            TaskKind::BackgroundAgent
                        } else {
                            TaskKind::Subagent
                        };
                        let label = input
                            .get("description")
                            .or_else(|| input.get("subagent_type"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(if async_bg {
                                "Background agent"
                            } else {
                                "Subagent"
                            })
                            .to_string();
                        let mut meta = serde_json::json!({
                            "tool": tool,
                            "tool_call_id": id,
                            "persists_after_turn": async_bg,
                        });
                        if let Some(sub) = input
                            .get("subagent_type")
                            .and_then(serde_json::Value::as_str)
                        {
                            meta["role"] = serde_json::json!(sub);
                        }
                        if let Some(model) = input.get("model").and_then(serde_json::Value::as_str)
                        {
                            meta["model"] = serde_json::json!(model);
                        }
                        let task = self.registry.register(thread_id, kind, label, meta);
                        if let Some(prompt) =
                            input.get("prompt").and_then(serde_json::Value::as_str)
                        {
                            self.registry.append_log(&task.id, prompt);
                        }
                        created.push(task);
                    }
                    "invoke_subagent" => {
                        let role = input
                            .get("Role")
                            .or_else(|| input.get("role"))
                            .or_else(|| input.get("TypeName"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("Subagent");
                        let mut meta = serde_json::json!({
                            "tool": tool,
                            "tool_call_id": id,
                            "role": role,
                            "persists_after_turn": true,
                        });
                        if let Some(model) = input.get("Model").and_then(serde_json::Value::as_str)
                        {
                            meta["model"] = serde_json::json!(model);
                        }
                        if let Some(ws) = input.get("Workspace").and_then(serde_json::Value::as_str)
                        {
                            meta["workspace"] = serde_json::json!(ws);
                        }
                        let task =
                            self.registry
                                .register(thread_id, TaskKind::Subagent, role, meta);
                        if let Some(prompt) =
                            input.get("Prompt").and_then(serde_json::Value::as_str)
                        {
                            self.registry.append_log(&task.id, prompt);
                        }
                        created.push(task);
                    }
                    "spawn_agent" => {
                        let label = input
                            .get("role")
                            .or_else(|| input.get("description"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("Subagent");
                        let meta = serde_json::json!({
                            "tool": tool,
                            "tool_call_id": id,
                            "role": label,
                            "persists_after_turn": true,
                        });
                        let task =
                            self.registry
                                .register(thread_id, TaskKind::Subagent, label, meta);
                        if let Some(prompt) = input
                            .get("prompt")
                            .or_else(|| input.get("message"))
                            .and_then(serde_json::Value::as_str)
                        {
                            self.registry.append_log(&task.id, prompt);
                        }
                        created.push(task);
                    }
                    "delegate_task" => {
                        let wait =
                            input.get("mode").and_then(serde_json::Value::as_str) == Some("wait");
                        let kind = if wait {
                            TaskKind::Subagent
                        } else {
                            TaskKind::BackgroundAgent
                        };
                        let label = input
                            .get("title")
                            .or_else(|| input.get("toolSummary"))
                            .or_else(|| input.get("role"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("Delegated agent");
                        let mut meta = serde_json::json!({
                            "tool": tool,
                            "tool_call_id": id,
                            "persists_after_turn": !wait,
                        });
                        if let Some(role) = input.get("role").and_then(serde_json::Value::as_str) {
                            meta["role"] = serde_json::json!(role);
                        }
                        if let Some(model) = input
                            .pointer("/target/model")
                            .and_then(serde_json::Value::as_str)
                        {
                            meta["model"] = serde_json::json!(model);
                        }
                        let task = self.registry.register(thread_id, kind, label, meta);
                        if let Some(body) = input.get("task").and_then(serde_json::Value::as_str) {
                            self.registry.append_log(&task.id, body);
                        }
                        created.push(task);
                    }
                    "run_workflow" => {
                        let label = input
                            .get("Description")
                            .and_then(serde_json::Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("Workflow");
                        let meta = serde_json::json!({
                            "tool": tool,
                            "tool_call_id": id,
                            "persists_after_turn": true,
                        });
                        let task = self.registry.register(
                            thread_id,
                            TaskKind::BackgroundAgent,
                            label,
                            meta,
                        );
                        created.push(task);
                    }
                    "swarm" => match input.get("action").and_then(serde_json::Value::as_str) {
                        Some("add") => {
                            let base = input
                                .get("name")
                                .and_then(serde_json::Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or("worker");
                            let brief = input
                                .get("brief")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("");
                            let model = input.get("model").and_then(serde_json::Value::as_str);
                            let workspace =
                                input.get("workspace").and_then(serde_json::Value::as_str);
                            let workers: Vec<(String, Option<&str>)> = if let Some(slices) =
                                input.get("tasks").and_then(serde_json::Value::as_array)
                            {
                                if slices.is_empty() {
                                    vec![(base.to_string(), None)]
                                } else {
                                    slices
                                        .iter()
                                        .enumerate()
                                        .map(|(i, slice)| {
                                            (format!("{base}-{}", i + 1), slice.as_str())
                                        })
                                        .collect()
                                }
                            } else if let Some(n) =
                                input.get("n").and_then(serde_json::Value::as_u64)
                            {
                                if n > 1 {
                                    (1..=n.min(32))
                                        .map(|i| (format!("{base}-{i}"), None))
                                        .collect()
                                } else {
                                    vec![(base.to_string(), None)]
                                }
                            } else {
                                vec![(base.to_string(), None)]
                            };
                            for (worker_name, slice) in workers {
                                let mut meta = serde_json::json!({
                                    "tool": "swarm",
                                    "tool_call_id": id,
                                    "worker_name": worker_name,
                                    "persists_after_turn": true,
                                });
                                if let Some(m) = model {
                                    meta["model"] = serde_json::json!(m);
                                }
                                if let Some(ws) = workspace {
                                    meta["workspace"] = serde_json::json!(ws);
                                }
                                let task = self.registry.register(
                                    thread_id,
                                    TaskKind::Swarm,
                                    worker_name,
                                    meta,
                                );
                                let log = match (slice, brief.is_empty()) {
                                    (Some(s), false) => format!("Target: {s}\n\n{brief}"),
                                    (Some(s), true) => format!("Target: {s}"),
                                    (None, false) => brief.to_string(),
                                    (None, true) => String::new(),
                                };
                                if !log.is_empty() {
                                    self.registry.append_log(&task.id, &log);
                                }
                                created.push(task);
                            }
                        }
                        Some("kill") => {
                            if let Some(name) =
                                input.get("name").and_then(serde_json::Value::as_str)
                            {
                                for task_id in self.registry.find_running_by_meta(
                                    thread_id,
                                    "worker_name",
                                    name,
                                ) {
                                    self.registry.complete_task(
                                        &task_id,
                                        TaskStatus::Killed,
                                        None,
                                        Some("Stopped via swarm kill."),
                                    );
                                }
                            }
                        }
                        Some("status") => {
                            self.status_checks
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .insert(id.clone());
                        }
                        Some("title") => {
                            if let Some(title) =
                                input.get("title").and_then(serde_json::Value::as_str)
                            {
                                for task in self.registry.get_by_thread(thread_id) {
                                    if task.kind == TaskKind::Swarm
                                        && task.status == TaskStatus::Running
                                    {
                                        self.registry.merge_meta(
                                            &task.id,
                                            serde_json::json!({ "swarm_title": title }),
                                        );
                                    }
                                }
                            }
                        }
                        _ => {}
                    },
                    "manage_subagents" => {
                        match input.get("Action").and_then(serde_json::Value::as_str) {
                            Some("kill_all") => {
                                self.registry.finish_thread_kind(
                                    thread_id,
                                    TaskKind::Subagent,
                                    TaskStatus::Killed,
                                );
                            }
                            Some("kill") => {
                                for cid in input
                                    .get("ConversationIds")
                                    .and_then(serde_json::Value::as_array)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(serde_json::Value::as_str)
                                {
                                    for task_id in self.registry.find_running_by_meta(
                                        thread_id,
                                        "conversation_id",
                                        cid,
                                    ) {
                                        self.registry.complete_task(
                                            &task_id,
                                            TaskStatus::Killed,
                                            None,
                                            Some("Subagent killed."),
                                        );
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    "task_cancel" => {
                        if let Some(ext_id) =
                            input.get("taskId").and_then(serde_json::Value::as_str)
                        {
                            for task_id in self.registry.find_running_by_meta(
                                thread_id,
                                "external_task_id",
                                ext_id,
                            ) {
                                self.registry.complete_task(
                                    &task_id,
                                    TaskStatus::Killed,
                                    None,
                                    Some("Delegated task cancelled."),
                                );
                            }
                        }
                    }
                    "workflow_stop" => {
                        self.registry.finish_thread_kind(
                            thread_id,
                            TaskKind::BackgroundAgent,
                            TaskStatus::Killed,
                        );
                    }
                    _ => {}
                }
                if !created.is_empty() {
                    let ids: Vec<String> = created.iter().map(|t| t.id.clone()).collect();
                    self.tool_tasks
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(id.clone(), ids);
                }
                created
            }
            QueryEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => {
                let mut created = Vec::new();
                if self
                    .status_checks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(tool_use_id)
                {
                    reconcile_swarm_status(&self.registry, thread_id, content);
                }
                if let Some(ext_id) = self
                    .task_status_checks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(tool_use_id)
                {
                    reconcile_task_status(&self.registry, thread_id, &ext_id, content, *is_error);
                }
                if let Some(pending) = self
                    .pending_commands
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(tool_use_id)
                {
                    if let Some((ext_id, log_path)) = parse_background_command_result(content) {
                        if !pending.is_daemon {
                            let mut patch = serde_json::json!({
                                "external_task_id": ext_id,
                                "persists_after_turn": true,
                            });
                            if let Some(path) = log_path {
                                patch["log_path"] = serde_json::json!(path);
                            }
                            if let Some(existing_id) = pending.registered_task_id {
                                self.registry.merge_meta(&existing_id, patch);
                                if !content.trim().is_empty() {
                                    self.registry.append_log(&existing_id, content);
                                }
                            } else {
                                if !pending.command.is_empty() {
                                    patch["command"] = serde_json::json!(pending.command);
                                }
                                let task = self.registry.register(
                                    thread_id,
                                    TaskKind::Shell,
                                    pending.label,
                                    patch,
                                );
                                if !content.trim().is_empty() {
                                    self.registry.append_log(&task.id, content);
                                }
                                created.push(task);
                            }
                        }
                        // Handled as a backgrounded command; drop any pre-registered
                        // synchronous tool_tasks mapping so it isn't immediately closed below.
                        self.tool_tasks
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .remove(tool_use_id);
                    }
                }
                let tracked = self
                    .tool_tasks
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(tool_use_id);
                if let Some(task_ids) = tracked {
                    let parsed = serde_json::from_str::<serde_json::Value>(content).ok();
                    let conversation_id = parsed
                        .as_ref()
                        .and_then(|v| {
                            v.get("conversationId")
                                .or_else(|| v.get("conversation_id"))
                                .and_then(serde_json::Value::as_str)
                        })
                        .map(str::to_string);
                    let external_task_id = parsed
                        .as_ref()
                        .and_then(|v| {
                            v.get("taskId")
                                .or_else(|| v.get("task_id"))
                                .or_else(|| v.get("shell_id"))
                                .and_then(serde_json::Value::as_str)
                        })
                        .map(str::to_string)
                        .or_else(|| parse_background_command_result(content).map(|(id, _)| id));
                    for task_id in task_ids {
                        let persists = self
                            .registry
                            .get(&task_id)
                            .and_then(|t| {
                                t.meta
                                    .get("persists_after_turn")
                                    .and_then(serde_json::Value::as_bool)
                            })
                            .unwrap_or(false);
                        if *is_error {
                            self.registry.complete_task(
                                &task_id,
                                TaskStatus::Failed,
                                Some(1),
                                Some(content),
                            );
                        } else if persists {
                            if let Some(cid) = &conversation_id {
                                self.registry.merge_meta(
                                    &task_id,
                                    serde_json::json!({ "conversation_id": cid }),
                                );
                            }
                            if let Some(tid) = &external_task_id {
                                self.registry.merge_meta(
                                    &task_id,
                                    serde_json::json!({ "external_task_id": tid }),
                                );
                            }
                        } else {
                            self.registry.complete_task(
                                &task_id,
                                TaskStatus::Exited,
                                Some(0),
                                Some(content),
                            );
                        }
                    }
                }
                created
            }
            _ => Vec::new(),
        }
    }

    /// Settle this turn's background tasks: the provider ended the turn on
    /// its own, or the caller left and the turn was abandoned. Tasks a newer
    /// turn on the thread started are left alone.
    fn finish(&self, consumer_alive: bool) {
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(PoisonError::into_inner));
        if consumer_alive {
            self.registry.mark_tasks_ended(&tasks);
        } else {
            self.registry.mark_tasks_killed(&tasks);
        }
    }
}

/// Update running `TaskKind::Swarm` entries when `swarm` `action: "status"`
/// reports that workers have become `waiting`, `stopped`, or `killed`.
fn reconcile_swarm_status(registry: &BackgroundTaskRegistry, thread_id: &str, content: &str) {
    let running: Vec<BackgroundTask> = registry
        .get_by_thread(thread_id)
        .into_iter()
        .filter(|t| t.kind == TaskKind::Swarm && t.status == TaskStatus::Running)
        .collect();
    if running.is_empty() {
        return;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(content) {
        let members = value
            .get("members")
            .or_else(|| value.get("workers"))
            .and_then(serde_json::Value::as_array)
            .or_else(|| value.as_array());
        if let Some(members) = members {
            for member in members {
                let Some(name) = member.get("name").and_then(serde_json::Value::as_str) else {
                    continue;
                };
                let state = member
                    .get("state")
                    .or_else(|| member.get("status"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let terminal = match state {
                    "killed" => Some(TaskStatus::Killed),
                    "waiting" | "stopped" | "done" | "completed" => Some(TaskStatus::Exited),
                    _ => None,
                };
                if let Some(status) = terminal {
                    for task_id in registry.find_running_by_meta(thread_id, "worker_name", name) {
                        registry.complete_task(&task_id, status.clone(), None, None);
                    }
                }
            }
            return;
        }
    }
    for line in content.lines() {
        let lower = line.to_ascii_lowercase();
        for task in &running {
            let Some(name) = task
                .meta
                .get("worker_name")
                .and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            if !lower.contains(&name.to_ascii_lowercase()) {
                continue;
            }
            if lower.contains("killed") {
                registry.complete_task(&task.id, TaskStatus::Killed, None, None);
            } else if lower.contains("stopped") || lower.contains("waiting") {
                registry.complete_task(&task.id, TaskStatus::Exited, None, None);
            }
        }
    }
}

fn is_error_event(event: &QueryEvent) -> bool {
    matches!(
        event,
        QueryEvent::Error(_) | QueryEvent::Result { is_error: true, .. }
    )
}

/// Extract `(external_task_id, optional_log_path)` when a shell/command tool
/// result indicates the run spilled over into a background task (e.g.
/// Antigravity's `"Tool is running as a background task with task id: ..."`).
fn parse_background_command_result(content: &str) -> Option<(String, Option<String>)> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(content) {
        let status = value
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if status.eq_ignore_ascii_case("running")
            || value.get("background").and_then(serde_json::Value::as_bool) == Some(true)
        {
            if let Some(id) = value
                .get("taskId")
                .or_else(|| value.get("task_id"))
                .or_else(|| value.get("backgroundTaskId"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let log = value
                    .get("logPath")
                    .or_else(|| value.get("log_path"))
                    .and_then(serde_json::Value::as_str)
                    .map(|p| p.strip_prefix("file://").unwrap_or(p).to_string());
                return Some((id.to_string(), log));
            }
        }
    }
    let lower = content.to_ascii_lowercase();
    if !lower.contains("background task") {
        return None;
    }
    let task_id = content.lines().find_map(|line| {
        let line_lower = line.to_ascii_lowercase();
        let at = line_lower.find("task id:")?;
        let rest = line[at + "task id:".len()..].trim();
        let token = rest
            .split_whitespace()
            .next()
            .map(|s| s.trim_matches(|c| matches!(c, '"' | '\'' | ',' | '.')))
            .filter(|s| !s.is_empty())?;
        Some(token.to_string())
    })?;
    let log_path = content.lines().find_map(|line| {
        let line_lower = line.to_ascii_lowercase();
        let at = line_lower.find("available at:")?;
        let raw = line[at + "available at:".len()..].trim();
        let path = raw.strip_prefix("file://").unwrap_or(raw).trim();
        (!path.is_empty()).then(|| path.to_string())
    });
    Some((task_id, log_path))
}

fn reconcile_task_status(
    registry: &BackgroundTaskRegistry,
    thread_id: &str,
    ext_id: &str,
    content: &str,
    is_error: bool,
) {
    let lower = content.to_ascii_lowercase();
    let exit_code = extract_exit_code(&lower);
    let terminal = if is_error || lower.contains("failed") || exit_code.is_some_and(|c| c != 0) {
        Some((TaskStatus::Failed, exit_code.or(Some(1))))
    } else if lower.contains("killed") || lower.contains("cancelled") || lower.contains("stopped") {
        Some((TaskStatus::Killed, exit_code))
    } else if lower.contains("exited")
        || lower.contains("finished")
        || lower.contains("completed")
        || lower.contains("not found")
    {
        Some((TaskStatus::Exited, exit_code.or(Some(0))))
    } else {
        None
    };
    if let Some((status, code)) = terminal {
        for task_id in registry.find_running_by_meta(thread_id, "external_task_id", ext_id) {
            registry.complete_task(&task_id, status.clone(), code, Some(content));
        }
    }
}

/// Complete running background tasks when a wakeup prompt announces
/// `Task id "<id>" finished` (or `Command exited with code N`).
fn reconcile_prompt_completions(registry: &BackgroundTaskRegistry, thread_id: &str, prompt: &str) {
    let running = registry.get_by_thread(thread_id);
    if !running.iter().any(|t| t.status == TaskStatus::Running) {
        return;
    }
    let lower = prompt.to_ascii_lowercase();
    if !(lower.contains("finished") || lower.contains("completed") || lower.contains("exited")) {
        return;
    }
    let exit_code = extract_exit_code(&lower);
    for task in running {
        if task.status != TaskStatus::Running {
            continue;
        }
        let Some(ext_id) = task
            .meta
            .get("external_task_id")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if prompt.contains(ext_id) {
            let (status, code) = if exit_code.is_some_and(|c| c != 0) {
                (TaskStatus::Failed, exit_code)
            } else {
                (TaskStatus::Exited, exit_code.or(Some(0)))
            };
            registry.complete_task(&task.id, status, code, None);
        }
    }
}

fn extract_exit_code(lower: &str) -> Option<i32> {
    for needle in ["exited with code ", "exit code ", "exit_code: "] {
        if let Some(at) = lower.find(needle) {
            let rest = lower[at + needle.len()..].trim_start();
            let digits: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            if let Ok(code) = digits.parse::<i32>() {
                return Some(code);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
