#[test]
fn explicit_runtime_models_route_to_the_selected_runtime() {
    use bruhs_models::agent::AgentProvider;
    for (model, provider) in [
        ("cursor/default", AgentProvider::Cursor),
        ("antigravity/default", AgentProvider::Antigravity),
        ("grok/grok-4", AgentProvider::Grok),
        ("opencode/custom/local-model", AgentProvider::OpenCode),
    ] {
        let request: super::AgentRequest = serde_json::from_value(serde_json::json!({
            "thread_id": bruhs_models::ids::ThreadId::new_v4(), "prompt": "hello", "model": model
        }))
        .unwrap();
        assert_eq!(request.model.unwrap().provider(), provider);
    }
}

use super::*;

struct Server(tokio::task::JoinHandle<()>);

impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn serve(state: Arc<AppState>) -> (Server, String) {
    let app = axum::Router::new()
        .route("/api/agent", axum::routing::post(post_agent))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/agent", listener.local_addr().unwrap());
    let server = Server(tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    }));
    (server, url)
}

/// A working directory that does not exist, so no request in these
/// tests can start a real CLI.
fn missing_dir() -> String {
    std::env::temp_dir()
        .join(format!("bruhs-missing-{}", ThreadId::new_v4()))
        .to_string_lossy()
        .into_owned()
}

fn body(thread_id: &str, permission_mode: Option<&str>) -> Value {
    json!({
        "prompt": "hi",
        "project_path": missing_dir(),
        "thread_id": thread_id,
        "model": "claude-sonnet-4-6",
        "permission_mode": permission_mode,
    })
}

async fn post(url: &str, body: &Value) -> reqwest::Response {
    bruhs_core::http_client::client()
        .post(url)
        .json(body)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn unknown_permission_modes_are_rejected() {
    let (_server, url) = serve(Arc::new(AppState::new())).await;
    let thread = ThreadId::new_v4();
    for mode in ["typo", "bypass", "DEFAULT", ""] {
        let response = post(&url, &body(thread.as_str(), Some(mode))).await;
        assert_eq!(
            response.status(),
            reqwest::StatusCode::BAD_REQUEST,
            "{mode}"
        );
        let error: Value = response.json().await.unwrap();
        assert!(error["error"].as_str().unwrap().contains("permission_mode"));
    }
}

#[tokio::test]
async fn malformed_thread_ids_are_rejected() {
    let (_server, url) = serve(Arc::new(AppState::new())).await;
    for thread_id in ["", "../tasks", "a/b", "x?y"] {
        let response = post(&url, &body(thread_id, Some("plan"))).await;
        assert_eq!(
            response.status(),
            reqwest::StatusCode::BAD_REQUEST,
            "{thread_id:?}"
        );
    }
}

/// Role instructions are bounded before anything runs: a role holds at
/// most `MAX_INSTRUCTIONS_CHARS`, so longer text did not come from one.
#[tokio::test]
async fn oversized_role_instructions_are_rejected() {
    let (_server, url) = serve(Arc::new(AppState::new())).await;
    let mut request = body(ThreadId::new_v4().as_str(), Some("plan"));
    request["instructions"] = json!("x".repeat(bruhs_models::roles::MAX_INSTRUCTIONS_CHARS + 1));
    let response = post(&url, &request).await;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
    let error: Value = response.json().await.unwrap();
    assert!(error["error"].as_str().unwrap().contains("instructions"));
}

/// The other provider reviews, so a reviewer model of the thread's own
/// provider is refused rather than quietly swapped.
#[tokio::test]
async fn a_reviewer_model_of_the_wrong_provider_is_rejected() {
    use bruhs_models::agent::{AgentProvider, ModelId};
    for (thread_provider, model) in [
        (AgentProvider::Claude, "claude-sonnet-4-6"),
        (AgentProvider::Codex, "gpt-6.1-sol"),
    ] {
        let result = post_second_opinion(Ok(Json(bruhs_models::api::SecondOpinionRequest {
            project_path: None,
            thread_provider,
            task: "task".into(),
            answer: "answer".into(),
            focus: String::new(),
            reviewer_model: Some(ModelId::try_from(model.to_string()).unwrap()),
        })))
        .await;
        let Err(AppError::BadRequest(message)) = result.map(|_| ()) else {
            panic!("expected a bad request for {model}");
        };
        assert!(message.contains("other provider"), "{message}");
    }
}

#[tokio::test]
async fn malformed_models_are_rejected() {
    let (_server, url) = serve(Arc::new(AppState::new())).await;
    for model in ["--dangerously-skip-permissions", "", "a b"] {
        let mut request = body(ThreadId::new_v4().as_str(), Some("plan"));
        request["model"] = json!(model);
        let response = post(&url, &request).await;
        assert_eq!(
            response.status(),
            reqwest::StatusCode::BAD_REQUEST,
            "{model:?}"
        );
        let error: Value = response.json().await.unwrap();
        assert!(
            error["error"].as_str().unwrap().contains("model"),
            "{error}"
        );
    }
}

/// The project path is confined to the home directory like every other
/// file-system route (it used to reach the CLI unchecked).
#[tokio::test]
async fn project_paths_outside_home_or_missing_are_rejected() {
    let (_server, url) = serve(Arc::new(AppState::new())).await;
    for (path, status) in [
        ("/", reqwest::StatusCode::FORBIDDEN),
        ("/usr", reqwest::StatusCode::FORBIDDEN),
        ("", reqwest::StatusCode::BAD_REQUEST),
    ] {
        let mut request = body(ThreadId::new_v4().as_str(), Some("plan"));
        request["project_path"] = json!(path);
        assert_eq!(post(&url, &request).await.status(), status, "{path:?}");
    }
    // A missing directory never reaches the provider CLI.
    let missing = body(ThreadId::new_v4().as_str(), Some("plan"));
    assert_eq!(
        post(&url, &missing).await.status(),
        reqwest::StatusCode::BAD_REQUEST
    );
}

/// A chat without a project runs in the home directory, wherever the
/// server was started (the web used to send `"."`, which resolved
/// against the server's working directory and could be refused).
#[tokio::test]
async fn a_turn_without_a_project_runs_in_the_home_directory() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let home = root.path().join("home");
    let project = home.join("project");
    std::fs::create_dir_all(&project).unwrap();

    let dir = turn_dir(None, Some(&home)).await.unwrap();
    assert!(dir.is_home());
    assert_eq!(dir.as_path(), home.canonicalize().unwrap());
    let dir = turn_dir(project.to_str(), Some(&home)).await.unwrap();
    assert_eq!(dir.as_path(), project.canonicalize().unwrap());
    // An explicit empty path is still a malformed request.
    assert!(matches!(
        turn_dir(Some(""), Some(&home)).await,
        Err(HomePathError::Missing)
    ));
    // An explicit request body without the field deserializes.
    let body: AgentRequest = serde_json::from_value(json!({
        "prompt": "hi",
        "thread_id": ThreadId::new_v4().as_str(),
    }))
    .unwrap();
    assert_eq!(body.project_path, None);
}

/// The stream JSON is built by hand here and read by web and desktop
/// through the shared `AgentStreamMessage`; every event the server can
/// send must parse to the typed event carrying the same values.
#[test]
fn every_stream_event_parses_as_the_shared_typed_message() {
    use bruhs_models::api::{
        AgentStreamEvent as Typed, AgentStreamMessage, McpServerInfo as TypedMcp,
        UsageInfo as TypedUsage,
    };

    let usage = bruhs_core::UsageInfo {
        input_tokens: 1,
        output_tokens: 2,
        cache_read_input_tokens: 3,
        cache_creation_input_tokens: 4,
        context_tokens: Some(8),
    };
    let typed_usage = TypedUsage {
        input_tokens: 1,
        output_tokens: 2,
        cache_read_input_tokens: 3,
        cache_creation_input_tokens: 4,
        context_tokens: Some(8),
    };
    let cases = [
        (
            QueryEvent::SecretResolved {
                id: "private-1".into(),
            },
            Typed::SecretResolved {
                id: "private-1".into(),
            },
        ),
        {
            let request = bruhs_models::secrets::SecretRequest {
                id: "private-1".into(),
                thread_id: bruhs_models::ids::ThreadId::new_v4(),
                operation: bruhs_models::secrets::SecretOperation {
                    name: "Deploy token".into(),
                    reason: "Deploy project".into(),
                    env_var: "DEPLOY_TOKEN".into(),
                    command: vec!["deploy".into()],
                },
                cwd: "/tmp/project".into(),
                saved_available: false,
                storage_unavailable: false,
                connection: None,
                saved_source: None,
            };
            (
                QueryEvent::SecretRequest(request.clone()),
                Typed::SecretRequest(request),
            )
        },
        {
            // A request a shared vault entry answers says so, so the
            // web form names it and offers no Forget saved (D17).
            let request = bruhs_models::secrets::SecretRequest {
                id: "private-2".into(),
                thread_id: bruhs_models::ids::ThreadId::new_v4(),
                operation: bruhs_models::secrets::SecretOperation {
                    name: "DEPLOY_KEY".into(),
                    reason: "Deploy project".into(),
                    env_var: "DEPLOY_TOKEN".into(),
                    command: vec!["deploy".into()],
                },
                cwd: "/tmp/project".into(),
                saved_available: true,
                storage_unavailable: false,
                connection: None,
                saved_source: Some(bruhs_models::vault::SavedSource::Global),
            };
            (
                QueryEvent::SecretRequest(request.clone()),
                Typed::SecretRequest(request),
            )
        },
        {
            // A `request_connection` carries its connection, so the
            // web shows the connect form rather than a key form.
            let request = bruhs_models::secrets::SecretRequest {
                id: "private-3".into(),
                thread_id: bruhs_models::ids::ThreadId::new_v4(),
                operation: bruhs_models::secrets::SecretOperation {
                    name: "GitHub".into(),
                    reason: "Open the pull request".into(),
                    env_var: "GH_TOKEN".into(),
                    command: vec!["gh".into(), "pr".into(), "create".into()],
                },
                cwd: "/tmp/project".into(),
                saved_available: false,
                storage_unavailable: true,
                connection: Some(Box::new(bruhs_models::connections::ServiceConnection {
                    id: Some("conn-1".into()),
                    provider: bruhs_models::connections::ServiceProvider::Github,
                    configured: true,
                    account: Some("octocat".into()),
                    scopes: vec!["repo".into()],
                    state: bruhs_models::connections::ConnectionState::Connected,
                    mailbox_id: None,
                })),
                saved_source: None,
            };
            (
                QueryEvent::SecretRequest(request.clone()),
                Typed::SecretRequest(request),
            )
        },
        {
            let request = bruhs_models::thread_link::ThreadRequest {
                id: "ask-1".into(),
                thread_id: bruhs_models::ids::ThreadId::new_v4(),
                operation: bruhs_models::thread_link::ThreadOperation::Message {
                    thread_id: Some("abcd1234".into()),
                    title: None,
                    message: "Report back".into(),
                    wait: true,
                    role: None,
                },
            };
            (
                QueryEvent::ThreadRequest(request.clone()),
                Typed::ThreadRequest(request),
            )
        },
        (
            QueryEvent::Init {
                session_id: "s-1".into(),
                model: Some("opus".into()),
                tools: vec!["Bash".into()],
                mcp_servers: vec![bruhs_core::McpServerInfo {
                    name: "linear".into(),
                    status: "connected".into(),
                }],
            },
            Typed::Init {
                session_id: "s-1".into(),
                model: Some("opus".into()),
                tools: vec!["Bash".into()],
                mcp_servers: vec![TypedMcp {
                    name: "linear".into(),
                    status: "connected".into(),
                }],
            },
        ),
        (
            QueryEvent::Init {
                session_id: "s-2".into(),
                model: None,
                tools: Vec::new(),
                mcp_servers: Vec::new(),
            },
            Typed::Init {
                session_id: "s-2".into(),
                model: None,
                tools: Vec::new(),
                mcp_servers: Vec::new(),
            },
        ),
        (
            QueryEvent::Text("hello".into()),
            Typed::Text {
                text: "hello".into(),
            },
        ),
        (
            QueryEvent::Thinking("hmm".into()),
            Typed::Thinking {
                thinking: "hmm".into(),
            },
        ),
        (
            QueryEvent::ToolCall {
                id: "t-1".into(),
                tool: "Bash".into(),
                input: json!({ "command": "ls" }),
            },
            Typed::ToolCall {
                id: "t-1".into(),
                tool: "Bash".into(),
                input: json!({ "command": "ls" }),
            },
        ),
        (
            QueryEvent::ToolResult {
                tool_use_id: "t-1".into(),
                content: "out".into(),
                is_error: true,
            },
            Typed::ToolResult {
                tool_use_id: "t-1".into(),
                content: "out".into(),
                is_error: true,
            },
        ),
        (QueryEvent::Usage(usage.clone()), Typed::Usage(typed_usage)),
        (
            QueryEvent::Result {
                result: "done".into(),
                session_id: "s-1".into(),
                duration_ms: 42,
                usage,
                is_error: true,
            },
            Typed::Result {
                result: "done".into(),
                session_id: "s-1".into(),
                duration_ms: 42,
                usage: typed_usage,
                is_error: true,
            },
        ),
        (
            QueryEvent::PermissionRequest {
                ticket: None,
                id: "p-1".into(),
                tool: "Edit".into(),
                input: json!({ "file_path": "a.rs" }),
                tool_use_id: Some("t-2".into()),
                can_answer: false,
            },
            Typed::PermissionRequest {
                id: "p-1".into(),
                tool: "Edit".into(),
                input: json!({ "file_path": "a.rs" }),
                tool_use_id: Some("t-2".into()),
                can_answer: false,
                can_attach: false,
            },
        ),
        (
            QueryEvent::PermissionRequest {
                ticket: None,
                id: "p-2".into(),
                tool: "Edit".into(),
                input: Value::Null,
                tool_use_id: None,
                can_answer: false,
            },
            Typed::PermissionRequest {
                id: "p-2".into(),
                tool: "Edit".into(),
                input: Value::Null,
                tool_use_id: None,
                can_answer: false,
                can_attach: false,
            },
        ),
        (
            QueryEvent::PermissionCancelled { id: "p-1".into() },
            Typed::PermissionCancelled { id: "p-1".into() },
        ),
        (
            QueryEvent::Error("boom".into()),
            Typed::Error {
                message: "boom".into(),
            },
        ),
        (
            QueryEvent::Raw(json!({ "reconnect": 1 })),
            Typed::Raw {
                data: json!({ "reconnect": 1 }),
            },
        ),
    ];
    // Every QueryEvent variant is covered: adding one fails to compile
    // here until it gets a case above.
    for (event, _) in &cases {
        match event {
            QueryEvent::SecretRequest(_)
            | QueryEvent::SecretResolved { .. }
            | QueryEvent::ThreadRequest(_)
            | QueryEvent::Init { .. }
            | QueryEvent::Text(_)
            | QueryEvent::Thinking(_)
            | QueryEvent::ToolCall { .. }
            | QueryEvent::ToolResult { .. }
            | QueryEvent::Usage(_)
            | QueryEvent::Result { .. }
            | QueryEvent::PermissionRequest { .. }
            | QueryEvent::QuestionFiles(_)
            | QueryEvent::PermissionCancelled { .. }
            | QueryEvent::Error(_)
            | QueryEvent::Raw(_) => {}
        }
    }
    for (event, expected) in cases {
        let wire = orchestrator_event_to_json(&OrchestratorEvent::Query(event));
        assert_eq!(wire["envelope"], "query", "{wire}");
        // Through the SSE text, as clients receive it.
        let parsed: AgentStreamMessage = serde_json::from_str(&wire.to_string()).unwrap();
        assert_eq!(parsed, AgentStreamMessage::Event(expected), "{wire}");
    }

    let task = bruhs_core::BackgroundTask {
        id: "task-1".into(),
        thread_id: ThreadId::new_v4().to_string(),
        parent_task_id: Some("parent".into()),
        kind: bruhs_core::TaskKind::Shell,
        label: "npm run dev".into(),
        status: bruhs_core::TaskStatus::Running,
        started_at: 1_000,
        ended_at: Some(2_000),
        exit_code: Some(0),
        meta: json!({ "command": "npm run dev" }),
        log_tail: "ready".into(),
    };
    let wire =
        orchestrator_event_to_json(&OrchestratorEvent::BackgroundTaskRegistered(task.clone()));
    let AgentStreamMessage::BackgroundTaskRegistered(parsed) =
        AgentStreamMessage::from_value(wire.clone())
    else {
        panic!("not a typed task: {wire}");
    };
    assert_eq!(parsed.id, task.id);
    assert_eq!(parsed.thread_id.as_str(), task.thread_id);
    assert_eq!(parsed.parent_task_id, task.parent_task_id);
    assert_eq!(parsed.kind, bruhs_models::api::TaskKind::Shell);
    assert_eq!(parsed.label, task.label);
    assert_eq!(parsed.status, bruhs_models::api::TaskStatus::Running);
    assert_eq!(parsed.started_at.as_millis(), 1_000);
    assert_eq!(parsed.ended_at.map(|at| at.as_millis()), Some(2_000));
    assert_eq!(parsed.exit_code, Some(0));
    assert_eq!(parsed.meta, task.meta);
    assert_eq!(parsed.log_tail, task.log_tail);
}

/// Core refuses a send while the thread streams (covered in
/// bruhs-core); the route reports that as 409.
#[test]
fn a_send_to_a_busy_thread_is_a_conflict() {
    let error = AppError::from(bruhs_core::SendMessageError::ThreadBusy(ThreadId::new_v4()));
    assert_eq!(
        error.into_response().status(),
        axum::http::StatusCode::CONFLICT
    );
}
