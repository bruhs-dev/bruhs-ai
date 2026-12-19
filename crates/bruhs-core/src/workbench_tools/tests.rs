use super::*;

#[tokio::test]
async fn delivery_preparation_binds_host_tasks_but_preserves_ordinary_chat_scope() {
    use axum::{
        extract::{OriginalUri, State},
        routing::{get, post},
        Json, Router,
    };
    use std::sync::Arc;
    use tokio::sync::Mutex;

    type Calls = Arc<Mutex<Vec<(String, Value)>>>;
    async fn record(
        State(calls): State<Calls>,
        OriginalUri(uri): OriginalUri,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        calls.lock().await.push((uri.path().into(), body));
        Json(json!({"id":"prepared-only"}))
    }
    let project = bruhs_os::temp::tempdir().unwrap();
    let working = bruhs_os::temp::tempdir().unwrap();
    let outside = bruhs_os::temp::tempdir().unwrap();
    let snapshot = json!({"tasks":[{"id":"host-task","project_path":project.path(),"working_path":working.path()}]});
    let calls = Calls::default();
    let app = Router::new()
        .route(
            "/api/coordination",
            get(move || {
                let snapshot = snapshot.clone();
                async move { Json(snapshot) }
            }),
        )
        .route("/api/delivery/prepare", post(record))
        .route("/api/delivery/tasks/{id}/prepare", post(record))
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let mut scope = Scope {
        endpoint,
        project: working.path().to_string_lossy().into_owned(),
        thread: "host-task".into(),
        read_only: false,
        mode: bruhs_models::PermissionMode::AcceptEdits,
        client: crate::http_client::client(),
        wait_client: crate::http_client::client(),
    };
    let args = json!({"action":{"type":"comment","number":42,"body":"Owner must review"},"timeout_seconds":5});
    scope.call("prepare_delivery", &args).await.unwrap();
    scope.project = outside.path().to_string_lossy().into_owned();
    assert!(scope.call("prepare_delivery", &args).await.is_err());
    scope.thread = "ordinary-chat".into();
    scope.project = project.path().to_string_lossy().into_owned();
    scope.call("prepare_delivery", &args).await.unwrap();
    assert!(scope
        .call(
            "task_work",
            &json!({"command":{"action":"set_effort","id":"ordinary-chat","effort":"max"}})
        )
        .await
        .is_err());
    scope.read_only = true;
    assert!(scope.call("prepare_delivery", &args).await.is_err());
    let observed = calls.lock().await.clone();
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0].0, "/api/delivery/tasks/host-task/prepare");
    assert!(observed[0].1.get("path").is_none());
    assert!(observed[0].1.get("source_task").is_none());
    assert_eq!(observed[1].0, "/api/delivery/prepare");
    assert_eq!(observed[1].1["path"], json!(scope.project));
    assert!(!catalogue(false).to_string().contains("task-source/forget"));
    server.abort();
}
#[test]
fn read_only_catalogue_cannot_launch_tools_or_task_work() {
    let tools = catalogue(true).to_string();
    assert!(tools.contains("workspace_status"));
    assert!(!tools.contains("local_browser"));
    assert!(!tools.contains("task_work"));
}
#[test]
fn the_thread_browser_offers_real_input_actions() {
    let schema = input_schema("local_browser");
    let command = &schema["properties"]["command"]["properties"];
    for action in ["click_at", "type", "key", "scroll"] {
        assert!(command["action"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!(action)));
    }
    for field in ["x", "y", "dx", "dy"] {
        assert_eq!(command[field]["type"], "number", "{field}");
    }
    assert_eq!(command["key"]["type"], "string");
    assert!(catalogue(false)
        .to_string()
        .contains("navigate/snapshot/click/click_at/type/key/scroll/fill"));
}
#[test]
fn tracker_tools_offer_only_linear() {
    for (tool, field) in [("delivery_read", "query"), ("prepare_delivery", "action")] {
        let schema = input_schema(tool);
        assert_eq!(
            schema["properties"][field]["properties"]["provider"]["enum"],
            json!(["linear"])
        );
    }
}

#[test]
fn forge_and_tracker_tools_prepare_without_an_owner_execution_capability() {
    let tools = catalogue(false).to_string();
    for capability in [
        "git_lab",
        "tracker_issue",
        "start_tracker_issue",
        "merge_native_stack",
    ] {
        assert!(tools.contains(capability));
    }
    for forbidden in [
        "execute-native-stack",
        "acknowledge_server_heads",
        "configure_tracker",
        "token",
    ] {
        assert!(
            !tools.contains(forbidden),
            "Agent catalogue exposed {forbidden}"
        );
    }
}
#[test]
fn task_summaries_carry_their_board_lane_and_pull_requests() {
    let board = json!({"cards":[{"id":"a","lane":"in_review","status":{"label":"Awaiting review","tone":"warning","busy":false},
            "branch":"bruhs/task-a","archived":false,"pulls":[{"number":7,"title":"Fix","url":"https://github.com/o/r/pull/7",
            "state":"open","checks":"passing","review_decision":"REVIEW_REQUIRED","mergeable":"MERGEABLE","comments":2}]}]});
    let summary = with_board(json!({"id":"a","title":"Fix","state":"completed"}), &board);
    assert_eq!(summary["lane"], "in_review");
    assert_eq!(summary["status"], "Awaiting review");
    assert_eq!(summary["branch"], "bruhs/task-a");
    assert_eq!(summary["pulls"][0]["number"], 7);
    assert_eq!(summary["pulls"][0]["review"], "REVIEW_REQUIRED");
    assert!(summary.get("archived").is_none());
    // A folded verification run, or a host without a board, stays plain.
    let plain = json!({"id":"v","title":"Verify","state":"completed"});
    assert_eq!(with_board(plain.clone(), &board), plain);
    assert_eq!(with_board(plain.clone(), &Value::Null), plain);
}
#[test]
fn helper_endpoint_cannot_be_redirected_to_external_hosts() {
    assert!(validate_endpoint("http://127.0.0.1:3001").is_ok());
    for url in [
        "https://example.com",
        "http://127.0.0.1.evil.test",
        "http://user@127.0.0.1:3001",
        "http://127.0.0.1:3001/evil",
    ] {
        assert!(validate_endpoint(url).is_err(), "{url}");
    }
}
#[test]
fn the_bruh_catalogue_offers_only_its_tools() {
    let names = |set: BruhToolSet| -> Vec<String> {
        bruh_catalogue(&set)["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let browser = BruhToolSet {
        browser: true,
        ..BruhToolSet::default()
    };
    let apps_and_mail = BruhToolSet {
        apps: true,
        mail: true,
        ..BruhToolSet::default()
    };
    assert_eq!(names(browser), ["local_browser"]);
    assert_eq!(
        names(apps_and_mail),
        ["app_request", "list_apps", "send_mail"]
    );
    assert!(names(BruhToolSet::default()).is_empty());
    let tools = bruh_catalogue(&browser);
    let schema = &tools["tools"][0]["inputSchema"];
    let command = &schema["properties"]["command"];
    let action = &command["properties"]["action"];
    assert_eq!(
        action["enum"],
        json!(bruhs_models::local_tools::BRUH_BROWSER_ACTIONS)
    );
    assert_eq!(action["type"], "string");
    // A vault fill names a login and a field, never a value.
    let secret = &command["properties"]["secret"];
    assert_eq!(
        secret["properties"]["field"]["enum"],
        json!([
            bruhs_models::vault::SecretField::Username,
            bruhs_models::vault::SecretField::Password,
            bruhs_models::vault::SecretField::Totp
        ])
    );
    assert_eq!(secret["required"], json!(["login_id", "field"]));
    assert_eq!(secret["additionalProperties"], false);
    // Key order depends on serde_json's preserve_order feature, which a
    // workspace build turns on; compare the set.
    let mut secret_fields: Vec<_> = secret["properties"].as_object().unwrap().keys().collect();
    secret_fields.sort();
    assert_eq!(secret_fields, ["field", "login_id"]);
    assert_eq!(command["properties"]["submit"]["type"], "boolean");
    assert_eq!(command["additionalProperties"], false);
    assert_eq!(schema["additionalProperties"], false);
    // No session, grant or operation: the helper is bound to one bruh.
    let fields: Vec<_> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(fields, ["command"]);
    let text = tools.to_string();
    for hidden in ["evaluate", "expression", "console", "network", "session_id"] {
        assert!(!text.contains(hidden), "{hidden}");
    }

    // The app and mail tools: their descriptions are the shared copy,
    // their inputs closed, and every tool goes through the permission
    // prompt (F13).
    let all = bruh_catalogue(&BruhToolSet {
        browser: true,
        apps: true,
        mail: true,
    });
    let all = all["tools"].as_array().unwrap();
    assert_eq!(all.len(), 4);
    for tool in all {
        assert_eq!(
            tool["annotations"],
            json!({"readOnlyHint": false}),
            "{}",
            tool["name"]
        );
        assert_eq!(
            tool["inputSchema"]["additionalProperties"], false,
            "{}",
            tool["name"]
        );
    }
    let tool = |name: &str| {
        all.iter()
            .find(|tool| tool["name"] == name)
            .unwrap()
            .clone()
    };
    use bruhs_models::crew::{
        APP_REQUEST_DESCRIPTION, LIST_APPS_DESCRIPTION, SEND_MAIL_DESCRIPTION,
    };
    let app_request = tool("app_request");
    assert_eq!(app_request["description"], APP_REQUEST_DESCRIPTION);
    assert_eq!(tool("list_apps")["description"], LIST_APPS_DESCRIPTION);
    let send_mail = tool("send_mail");
    assert_eq!(send_mail["description"], SEND_MAIL_DESCRIPTION);
    let request = &app_request["inputSchema"];
    assert_eq!(request["required"], json!(["app", "method", "path"]));
    assert_eq!(
        request["properties"]["method"]["enum"],
        json!(["GET", "POST", "PUT", "PATCH", "DELETE"])
    );
    let mut request_fields: Vec<_> = request["properties"].as_object().unwrap().keys().collect();
    request_fields.sort();
    assert_eq!(
        request_fields,
        ["account", "app", "body", "method", "path", "query"]
    );
    let mail = &send_mail["inputSchema"];
    assert_eq!(mail["required"], json!(["to", "body"]));
    let reply = &mail["properties"]["reply"];
    assert_eq!(
        reply["required"],
        json!(["external_thread_id", "message_id"])
    );
    assert_eq!(reply["additionalProperties"], false);
    let mut mail_fields: Vec<_> = mail["properties"].as_object().unwrap().keys().collect();
    mail_fields.sort();
    assert_eq!(
        mail_fields,
        ["bcc", "body", "cc", "from", "reply", "subject", "to"]
    );
    let list = tool("list_apps");
    assert!(list["inputSchema"]["required"]
        .as_array()
        .unwrap()
        .is_empty());
    // No input names a header, a host or a token.
    for tool in all {
        let schema = tool["inputSchema"].to_string().to_lowercase();
        for hidden in ["header", "host", "token", "authorization"] {
            assert!(!schema.contains(hidden), "{}: {hidden}", tool["name"]);
        }
    }
}

#[test]
fn the_bruh_tool_set_reads_known_words_only() {
    assert_eq!(
        BruhToolSet::parse("browser,apps,mail"),
        BruhToolSet {
            browser: true,
            apps: true,
            mail: true
        }
    );
    assert_eq!(
        BruhToolSet::parse("apps, shell ,,secrets"),
        BruhToolSet {
            apps: true,
            ..BruhToolSet::default()
        }
    );
    assert_eq!(BruhToolSet::parse(""), BruhToolSet::default());
    let tools = BruhTools {
        agent_id: "a".into(),
        browser: true,
        apps: false,
        mail: true,
    };
    assert_eq!(tools.words(), "browser,mail");
    assert_eq!(
        BruhToolSet::parse(&tools.words()),
        BruhToolSet {
            browser: true,
            mail: true,
            ..BruhToolSet::default()
        }
    );
}

fn bruh_scope(endpoint: String) -> BruhScope {
    BruhScope {
        endpoint,
        agent_id: "a".into(),
        tools: BruhToolSet {
            browser: true,
            ..BruhToolSet::default()
        },
        client: crate::http_client::client(),
    }
}

#[tokio::test]
async fn the_bruh_helper_calls_its_own_computer_route() {
    use bruhs_mock_http::matchers::{body_json, method, path};
    use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/reactive/agents/a/computer/command"))
        .and(body_json(json!({"command":{"action":"snapshot"}})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"text":"page"})))
        .expect(1)
        .mount(&server)
        .await;
    let scope = bruh_scope(server.uri());
    // Only `command` is sent, whatever else the model adds.
    let reply = scope
        .call(
            "local_browser",
            &json!({"command":{"action":"snapshot"},"session_id":"other","page_url":"x"}),
        )
        .await
        .unwrap();
    assert_eq!(reply, json!({"text":"page"}));
    // Without app or mail tools in its set, those are unknown too.
    for name in [
        "workspace_status",
        "task_work",
        "local_device",
        "app_request",
        "list_apps",
        "send_mail",
        "",
    ] {
        let error = scope.call(name, &json!({})).await.unwrap_err();
        assert_eq!(error.to_string(), "Unknown workbench tool.", "{name}");
    }
    server.verify().await;
}

#[tokio::test]
async fn the_bruh_helper_returns_the_route_refusal() {
    use bruhs_mock_http::matchers::{method, path};
    use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let off = bruhs_models::crew::COMPUTER_OFF_DENIAL;
    Mock::given(method("POST"))
        .and(path("/api/reactive/agents/a/computer/command"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({"error": off})))
        .mount(&server)
        .await;
    let error = bruh_scope(server.uri())
        .call("local_browser", &json!({"command":{"action":"snapshot"}}))
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), off);
}

#[tokio::test]
async fn the_bruh_helper_sends_app_calls_to_its_own_route() {
    use bruhs_mock_http::matchers::{body_json, method, path};
    use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    // The input goes through as the bruh wrote it: the gate's one-shot
    // allowance is matched on it.
    let call = json!({"app":"github","method":"GET","path":"/user","extra":{"x":1.5}});
    Mock::given(method("POST"))
        .and(path("/api/reactive/agents/a/apps"))
        .and(body_json(json!({"tool":"app_request","input":call})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status":200})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/reactive/agents/a/apps"))
        .and(body_json(json!({"tool":"list_apps","input":{}})))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"error": bruhs_models::crew::CALL_NOT_APPROVED})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let apps = BruhScope {
        tools: BruhToolSet {
            apps: true,
            ..BruhToolSet::default()
        },
        ..bruh_scope(server.uri())
    };
    assert_eq!(
        apps.call("app_request", &call).await.unwrap(),
        json!({"status":200})
    );
    // The route's refusal is the tool's error.
    let refused = apps.call("list_apps", &json!({})).await.unwrap_err();
    assert_eq!(refused.to_string(), bruhs_models::crew::CALL_NOT_APPROVED);
    // A tool outside the set never reaches the route.
    for name in ["send_mail", "local_browser"] {
        let error = apps.call(name, &json!({})).await.unwrap_err();
        assert_eq!(error.to_string(), "Unknown workbench tool.", "{name}");
    }
    let mail = BruhScope {
        tools: BruhToolSet {
            mail: true,
            ..BruhToolSet::default()
        },
        ..bruh_scope(server.uri())
    };
    let error = mail.call("app_request", &call).await.unwrap_err();
    assert_eq!(error.to_string(), "Unknown workbench tool.");
    server.verify().await;
}

/// A helper environment holding exactly `pairs`.
fn helper_env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let env: HashMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    move |key| env.get(key).cloned()
}

#[test]
fn the_helper_serves_a_bruh_when_its_id_is_set() {
    let url = (ENDPOINT_ENV, "http://127.0.0.1:3001");
    let thread = [
        url,
        ("BRUHS_WORKBENCH_PROJECT", "/p"),
        ("BRUHS_WORKBENCH_THREAD", "t"),
        ("BRUHS_WORKBENCH_MODE", "default"),
        ("BRUHS_WORKBENCH_READ_ONLY", "1"),
    ];
    // The endpoint and the bruh's id alone are enough.
    let bruh = helper(
        helper_env(&[url, (BRUH_ENV, "a")]),
        crate::http_client::client(),
    );
    assert!(
        matches!(bruh, Ok(Helper::Bruh(scope)) if scope.agent_id == "a" && scope.tools == BruhToolSet::default())
    );
    // Its tools come from its own variable; unknown words are ignored.
    let tools = helper(
        helper_env(&[url, (BRUH_ENV, "a"), (BRUH_TOOLS_ENV, "apps,shell")]),
        crate::http_client::client(),
    );
    assert!(
        matches!(tools, Ok(Helper::Bruh(scope)) if scope.tools == BruhToolSet {
            apps: true,
            ..BruhToolSet::default()
        })
    );
    // The bruh's id wins over any thread scope beside it.
    let both = helper(
        helper_env(&[thread.as_slice(), &[(BRUH_ENV, "a")]].concat()),
        crate::http_client::client(),
    );
    assert!(matches!(both, Ok(Helper::Bruh(_))));
    let turn = helper(helper_env(&thread), crate::http_client::client());
    assert!(matches!(turn, Ok(Helper::Thread(scope)) if scope.read_only && scope.thread == "t"));
    // A thread helper still needs its whole scope.
    let Err(missing) = helper(helper_env(&[url]), crate::http_client::client()) else {
        panic!("a thread helper without its scope starts");
    };
    assert_eq!(
        missing.to_string(),
        "Missing workbench scope BRUHS_WORKBENCH_PROJECT."
    );
    let Err(no_url) = helper(helper_env(&[(BRUH_ENV, "a")]), crate::http_client::client()) else {
        panic!("a helper without an endpoint starts");
    };
    assert_eq!(
        no_url.to_string(),
        "Missing workbench scope BRUHS_WORKBENCH_URL."
    );
}

#[test]
fn the_bruh_route_escapes_the_agent_id() {
    let scope = BruhScope {
        agent_id: "../x?y".into(),
        ..bruh_scope("http://127.0.0.1:3001".into())
    };
    assert_eq!(
        scope.route(&["computer", "command"]).unwrap(),
        "http://127.0.0.1:3001/api/reactive/agents/..%2Fx%3Fy/computer/command"
    );
    assert_eq!(
        scope.route(&["apps"]).unwrap(),
        "http://127.0.0.1:3001/api/reactive/agents/..%2Fx%3Fy/apps"
    );
}

#[test]
fn delegation_scope_follows_lineage_across_worktrees_and_rejects_siblings() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let worktree = bruhs_os::temp::tempdir().unwrap();
    let child = bruhs_os::temp::tempdir().unwrap();
    let scope = Scope {
        endpoint: "http://127.0.0.1:3001".into(),
        project: worktree.path().to_string_lossy().into(),
        thread: "parent".into(),
        read_only: false,
        mode: bruhs_models::PermissionMode::Default,
        client: crate::http_client::client(),
        wait_client: crate::http_client::client(),
    };
    let snapshot = json!({"tasks":[{"id":"parent","project_path":root.path(),"working_path":worktree.path()},{"id":"child","parent_id":"parent","project_path":root.path(),"working_path":child.path()},{"id":"sibling","project_path":root.path(),"working_path":root.path()}]});
    assert!(scope.scoped_task(&snapshot, "child").is_ok());
    assert!(scope.scoped_task(&snapshot, "sibling").is_err());
    assert!(!descendant(
        &[
            json!({"id":"a","parent_id":"b"}),
            json!({"id":"b","parent_id":"a"})
        ],
        "parent",
        "a"
    ));
}
