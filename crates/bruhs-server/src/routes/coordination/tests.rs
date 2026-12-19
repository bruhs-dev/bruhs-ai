use super::*;

#[tokio::test]
async fn remote_model_prices_require_an_explicit_edit_grant() {
    use bruhs_models::agent_extensions::UsageModelPricing;
    use serde_json::json;

    let root = bruhs_os::temp::tempdir().unwrap();
    let workbench = root.path().join("workbench");
    let desktop = root.path().join("desktop.json");
    std::fs::write(&desktop, "{}").unwrap();
    let runtime = CoordinationRuntime::open(
        root.path().join("tasks.json"),
        Arc::new(bruhs_core::AppState::new()),
    )
    .await
    .unwrap();
    let legacy = serde_json::from_value(json!({"kind":"project_usage_history"})).unwrap();
    let reader = runtime.issue_access(legacy, 60).await.unwrap();
    let writer = runtime
        .issue_access(
            AccessScope::ProjectUsageHistory {
                rename: false,
                limits: false,
                edit_prices: true,
            },
            60,
        )
        .await
        .unwrap();
    let delivery = bruhs_core::delivery::DeliveryService::open(root.path().join("delivery"))
        .await
        .unwrap();
    let app = remote_router_with_state(
        runtime.clone(),
        BoardLinks::new(delivery),
        Some(desktop),
        Some(workbench.clone()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let projects = format!("http://{}/api/projects", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = bruhs_core::http_client::client();
    let url = format!("{projects}/usage/model-prices");
    let request = |token: &str, body: serde_json::Value| {
        client.post(&url).bearer_auth(token).json(&body).send()
    };
    let empty = json!({"price":null,"alias":null});
    let changes = json!([
        {"model":"codex/canonical","expected":empty,"edit":{"price":{
            "input_per_million":3.0,"output_per_million":4.0
        }}},
        {"model":"codex/preview","expected":empty,"edit":{"alias":"codex/canonical"}}
    ]);
    for (grant, can_edit) in [(&reader, "false"), (&writer, "true")] {
        let inventory = client
            .get(&projects)
            .bearer_auth(&grant.token)
            .send()
            .await
            .unwrap();
        assert_eq!(inventory.status(), StatusCode::OK);
        assert_eq!(inventory.headers()["x-bruhs-edit-usage-prices"], can_edit);
    }
    assert_eq!(
        client
            .get(&url)
            .bearer_auth(&reader.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&reader.token, changes.clone())
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert!(!workbench.join("agents.json").exists());
    for _ in 0..2 {
        assert_eq!(
            request(&writer.token, changes.clone())
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
    }
    let read = client
        .get(&url)
        .bearer_auth(&writer.token)
        .send()
        .await
        .unwrap();
    assert_eq!(read.headers()[header::CACHE_CONTROL], "no-store");
    let rows: std::collections::BTreeMap<String, UsageModelPricing> = read.json().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows["codex/preview"].alias.as_deref(),
        Some("codex/canonical")
    );
    let stale = json!([{"model":"codex/preview","expected":empty,"edit":{"alias":"other"}}]);
    assert_eq!(
        request(&writer.token, stale).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    runtime.revoke_access(&writer.grant.id).await.unwrap();
    drop(runtime);
    assert_eq!(
        request(&writer.token, changes).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    server.abort();
}

#[tokio::test]
#[expect(
    clippy::significant_drop_tightening,
    reason = "test runtime stays alive until the server task is aborted"
)]
async fn paired_projects_only_return_saved_checkout_metadata() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let checkout = root.path().join("source");
    let legacy = root.path().join("legacy");
    std::fs::create_dir(&checkout).unwrap();
    for args in [
        vec!["init", "-q"],
        vec![
            "remote",
            "add",
            "origin",
            "https://bob:secret@example.org/group/app.git?q=private",
        ],
    ] {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(&checkout)
            .status()
            .unwrap()
            .success());
    }
    let saved = root.path().join("desktop.json");
    std::fs::write(&saved, serde_json::to_vec(&serde_json::json!({
            "project_list":{"entries":[{"name":"Workbench","path":checkout}],"titles":{(checkout.to_str().unwrap()):"Studio editor","/private-folder":"Private name"}},
            "recent_projects":[{"name":"Duplicated","path":checkout}],
            "threads":[
                {"project_name":"Legacy","project_settings_root":legacy,"project_path":"/private-worktree","messages":["private message"]},
                {"project_name":"","project_path":"/private-chat"},
            ],
        })).unwrap()).unwrap();
    let runtime = CoordinationRuntime::open(
        root.path().join("tasks.json"),
        Arc::new(bruhs_core::AppState::new()),
    )
    .await
    .unwrap();
    let access = runtime
        .issue_access(AccessScope::Projects, 60)
        .await
        .unwrap();
    let writer = runtime
        .issue_access(AccessScope::ProjectNames, 60)
        .await
        .unwrap();
    let other = runtime
        .issue_access(AccessScope::Keybindings { editable: true }, 60)
        .await
        .unwrap();
    let delivery = bruhs_core::delivery::DeliveryService::open(root.path().join("delivery"))
        .await
        .unwrap();
    let reactive = bruhs_core::reactive::ReactiveRuntime::open(root.path().join("automations.db"))
        .await
        .unwrap();
    let workbench = root.path().join("workbench");
    bruhs_core::agent_extensions::record_at(
        &workbench,
        bruhs_models::agent_extensions::UsageRecord {
            id: "private-receipt".into(),
            thread_id: "private-thread".into(),
            session_id: Some("private-session".into()),
            model: "gpt-5.5".into(),
            project: "private-project".into(),
            at: bruhs_time::Timestamp::now().as_secs(),
            input: 25,
            output: 8,
            cache_read: 0,
            cache_write: 0,
            requested_speed: Default::default(),
            cli_cost_usd: None,
        },
    )
    .unwrap();
    let app = remote_router_with_state(
        runtime.clone(),
        BoardLinks::new(delivery),
        Some(saved),
        Some(workbench),
    )
    .layer(axum::Extension(reactive));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = bruhs_core::http_client::client();
    let url = format!("{base}/projects");
    let schedules_url = format!("{url}/scheduled-tasks");
    for old in [&access.token, &writer.token, &other.token] {
        assert_eq!(
            client
                .get(&schedules_url)
                .bearer_auth(old)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let editor_url = format!("{base}/projects/task-editor/missing");
    for restricted in [&access.token, &writer.token, &other.token] {
        assert_eq!(
            client
                .get(&editor_url)
                .bearer_auth(restricted)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let editor = runtime
        .issue_access(
            AccessScope::ProjectSchedules {
                rename: false,
                toggle: false,
                run: false,
                delete: false,
                deliveries: false,
                usage: false,
                usage_history: false,
                edit_usage_prices: false,
                edit: true,
                conversations: false,
                read_threads: false,
                reply_threads: false,
            },
            60,
        )
        .await
        .unwrap();
    assert_eq!(
        client
            .get(&url)
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .headers()["x-bruhs-edit-scheduled-tasks"],
        "true"
    );
    assert_eq!(
        client
            .get(&editor_url)
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        client
            .get(format!("{url}/task-models"))
            .query(&[("path", "/private-folder")])
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    let search = format!("{url}/task-conversations");
    let thread_url = format!("{schedules_url}/missing/thread/owner-thread");
    assert_eq!(
        client
            .get(&thread_url)
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let reader = runtime
        .issue_access(
            AccessScope::ProjectSchedules {
                rename: false,
                toggle: false,
                run: false,
                delete: false,
                deliveries: false,
                usage: false,
                usage_history: false,
                edit_usage_prices: false,
                edit: false,
                conversations: false,
                read_threads: true,
                reply_threads: false,
            },
            60,
        )
        .await
        .unwrap();
    assert_eq!(
        client
            .get(&thread_url)
            .bearer_auth(&reader.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        client
            .post(&thread_url)
            .bearer_auth(&reader.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let project = checkout.to_str().unwrap();
    assert_eq!(
        client
            .get(&search)
            .query(&[("path", project)])
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let picker = runtime
        .issue_access(
            AccessScope::ProjectSchedules {
                rename: false,
                toggle: false,
                run: false,
                delete: false,
                deliveries: false,
                usage: false,
                usage_history: false,
                edit_usage_prices: false,
                edit: true,
                conversations: true,
                read_threads: false,
                reply_threads: false,
            },
            60,
        )
        .await
        .unwrap();
    assert_eq!(
        client
            .get(&url)
            .bearer_auth(&picker.token)
            .send()
            .await
            .unwrap()
            .headers()["x-bruhs-task-conversations"],
        "true"
    );
    let private = client
        .get(&search)
        .query(&[("path", "/private-folder")])
        .bearer_auth(&picker.token)
        .send()
        .await
        .unwrap();
    assert_eq!(private.status(), StatusCode::BAD_REQUEST);
    runtime.revoke_access(&picker.grant.id).await.unwrap();
    assert_eq!(
        client
            .get(&search)
            .query(&[("path", project)])
            .bearer_auth(&picker.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    runtime.revoke_access(&editor.grant.id).await.unwrap();
    assert_eq!(
        client
            .get(&editor_url)
            .bearer_auth(&editor.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let usage_url = format!("{url}/usage");
    let history_url = format!("{usage_url}/history");
    let get_history = |token: &str, days: u16| {
        client
            .get(&history_url)
            .query(&[("days", days)])
            .bearer_auth(token)
            .send()
    };
    for token in [&access.token, &writer.token, &other.token] {
        assert_eq!(
            client
                .get(&usage_url)
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for rename in [false, true] {
        let grant = runtime
            .issue_access(AccessScope::ProjectUsage { rename }, 60)
            .await
            .unwrap();
        let inventory = client
            .get(&url)
            .bearer_auth(&grant.token)
            .send()
            .await
            .unwrap();
        assert_eq!(inventory.headers()["x-bruhs-read-usage"], "true");
        assert_eq!(inventory.headers()["x-bruhs-read-usage-history"], "false");
        assert_eq!(
            get_history(&grant.token, 30).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            inventory.headers()["x-bruhs-edit-project-names"],
            rename.to_string().as_str()
        );
        assert_eq!(inventory.headers()["x-bruhs-read-scheduled-tasks"], "false");
        for route in [
            &schedules_url,
            &format!("{base}/keybindings"),
            &format!("{base}/tasks"),
        ] {
            assert_eq!(
                client
                    .get(route)
                    .bearer_auth(&grant.token)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
        runtime.revoke_access(&grant.grant.id).await.unwrap();
        assert_eq!(
            client
                .get(&usage_url)
                .bearer_auth(&grant.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let history_grant = runtime
        .issue_access(
            AccessScope::ProjectUsageHistory {
                rename: false,
                limits: false,
                edit_prices: false,
            },
            60,
        )
        .await
        .unwrap();
    let inventory = client
        .get(&url)
        .bearer_auth(&history_grant.token)
        .send()
        .await
        .unwrap();
    assert_eq!(inventory.headers()["x-bruhs-read-usage"], "false");
    assert_eq!(inventory.headers()["x-bruhs-read-usage-history"], "true");
    assert_eq!(
        get_history(&history_grant.token, 91)
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    let history = get_history(&history_grant.token, 30).await.unwrap();
    assert_eq!(history.status(), StatusCode::OK);
    assert_eq!(history.headers()[header::CACHE_CONTROL], "no-store");
    let history = history.text().await.unwrap();
    assert!(!history.contains("private-"));
    let history: bruhs_models::agent_extensions::SharedUsageHistory =
        serde_json::from_str(&history).unwrap();
    assert_eq!(history.by_model["gpt-5.5"].input, 25);
    assert_eq!(history.breakdown.sessions_by_provider["codex"], 1);
    let hourly = client
        .get(&history_url)
        .query(&bruhs_models::agent_extensions::UsageHistoryPeriod {
            days: None,
            last_24h_ending_at: Some(bruhs_time::Timestamp::now().as_secs() + 1),
            provider: Some(bruhs_models::agent::AgentProvider::Codex),
            providers: None,
        })
        .bearer_auth(&history_grant.token)
        .send()
        .await
        .unwrap();
    assert_eq!(hourly.status(), StatusCode::OK);
    let hourly: bruhs_models::agent_extensions::SharedUsageHistory = hourly.json().await.unwrap();
    assert!(hourly.by_day.is_empty());
    assert_eq!(
        hourly.by_hour.values().map(|hour| hour.input).sum::<u64>(),
        25
    );
    assert_eq!(
        client
            .get(&usage_url)
            .bearer_auth(&history_grant.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    runtime
        .revoke_access(&history_grant.grant.id)
        .await
        .unwrap();
    assert_eq!(
        get_history(&history_grant.token, 30)
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let run_url = format!(
        "{schedules_url}/missing/runs/{}",
        bruhs_models::Uuid::new_v4()
    );
    let run_request = |token: &str| client.put(&run_url).bearer_auth(token).send();
    let toggle_request = |token: &str| {
        client
            .put(format!("{schedules_url}/missing/enabled"))
            .bearer_auth(token)
            .json(&serde_json::json!({"enabled":true}))
            .send()
    };
    for old in [&access.token, &writer.token, &other.token] {
        assert_eq!(
            toggle_request(old).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            run_request(old).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    let delete_request = |token: &str| {
        client
            .delete(format!("{schedules_url}/missing"))
            .bearer_auth(token)
            .send()
    };
    for (rename, toggle, run, delete, deliveries) in [
        (false, false, false, false, false),
        (true, false, false, false, false),
        (false, true, false, false, false),
        (true, true, false, false, false),
        (false, false, true, false, false),
        (true, true, true, false, false),
        (false, false, false, true, false),
        (true, true, true, true, false),
        (false, false, false, false, true),
        (true, true, true, true, true),
    ] {
        let grant = runtime
            .issue_access(
                AccessScope::ProjectSchedules {
                    rename,
                    toggle,
                    run,
                    delete,
                    deliveries,
                    usage: false,
                    usage_history: false,
                    edit_usage_prices: false,
                    edit: false,
                    conversations: false,
                    read_threads: false,
                    reply_threads: false,
                },
                60,
            )
            .await
            .unwrap();
        let response = client
            .get(&url)
            .bearer_auth(&grant.token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers()["x-bruhs-edit-scheduled-tasks"], "false");
        assert_eq!(
            client
                .get(&editor_url)
                .bearer_auth(&grant.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(response.headers()["x-bruhs-read-usage"], "false");
        assert_eq!(response.headers()["x-bruhs-read-scheduled-tasks"], "true");
        assert_eq!(
            response.headers()["x-bruhs-toggle-scheduled-tasks"],
            toggle.to_string().as_str()
        );
        assert_eq!(
            response.headers()["x-bruhs-run-scheduled-tasks"],
            run.to_string().as_str()
        );
        assert_eq!(
            response.headers()["x-bruhs-webhook-deliveries"],
            deliveries.to_string().as_str()
        );
        for suffix in ["deliveries", "deliveries/one"] {
            let response = client
                .get(format!("{schedules_url}/missing/{suffix}"))
                .bearer_auth(&grant.token)
                .send()
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                if deliveries {
                    StatusCode::NOT_FOUND
                } else {
                    StatusCode::FORBIDDEN
                }
            );
        }
        assert_eq!(
            response.headers()["x-bruhs-delete-scheduled-tasks"],
            delete.to_string().as_str()
        );
        assert_eq!(
            delete_request(&grant.token).await.unwrap().status(),
            if delete {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::FORBIDDEN
            }
        );
        assert_eq!(
            run_request(&grant.token).await.unwrap().status(),
            if run {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::FORBIDDEN
            }
        );
        assert_eq!(
            toggle_request(&grant.token).await.unwrap().status(),
            if toggle {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::FORBIDDEN
            }
        );
        assert_eq!(
            response.headers()["x-bruhs-edit-project-names"],
            if rename { "true" } else { "false" }
        );
        let response = client
            .get(&schedules_url)
            .bearer_auth(&grant.token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .json::<Vec<bruhs_models::reactive::ScheduledTaskSummary>>()
                .await
                .unwrap(),
            vec![]
        );
        for endpoint in ["tasks", "changes", "keybindings"] {
            assert_eq!(
                client
                    .get(format!("{base}/{endpoint}"))
                    .bearer_auth(&grant.token)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
        runtime.revoke_access(&grant.grant.id).await.unwrap();
        assert_eq!(
            client
                .get(format!("{schedules_url}/missing/deliveries/one"))
                .bearer_auth(&grant.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            delete_request(&grant.token).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            run_request(&grant.token).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            toggle_request(&grant.token).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            client
                .get(&schedules_url)
                .bearer_auth(&grant.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    let response = client
        .get(&url)
        .bearer_auth(&access.token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["x-bruhs-edit-project-names"], "false");
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(
        body,
        serde_json::json!([
            {"name":"Legacy","path":legacy,"identity":null},
            {"name":"Studio editor","title":"Studio editor","path":checkout,"identity":{"label":"example.org/group/app","repository":"remote:example.org/group/app","relative_path":""}}
        ])
    );
    for path in ["tasks", "changes", "board", "keybindings"] {
        assert_eq!(
            client
                .get(format!("{base}/{path}"))
                .bearer_auth(&access.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        client
            .post(&url)
            .bearer_auth(&access.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    let read = |bearer: &str| client.get(&url).bearer_auth(bearer).send();
    let post = |bearer: &str, expected: serde_json::Value, title: Option<&str>| {
        client
            .post(format!("{url}/names"))
            .bearer_auth(bearer)
            .json(&serde_json::json!({"expected": expected, "title": title}))
            .send()
    };
    let expected = serde_json::json!({(checkout.to_str().unwrap()):"Studio editor",(legacy.to_str().unwrap()):null});
    assert_eq!(
        read(&writer.token).await.unwrap().headers()["x-bruhs-edit-project-names"],
        "true"
    );
    for token in [&access.token, &other.token] {
        assert_eq!(
            post(token, expected.clone(), Some("Editor"))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for path in ["tasks", "keybindings", "changes"] {
        assert_eq!(
            client
                .get(format!("{base}/{path}"))
                .bearer_auth(&writer.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for _ in 0..2 {
        assert_eq!(
            post(&writer.token, expected.clone(), Some("Editor"))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
    }
    let stale = serde_json::json!({(checkout.to_str().unwrap()):"Studio editor",(legacy.to_str().unwrap()):"Editor"});
    assert_eq!(
        post(&writer.token, stale, Some("New"))
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        post(
            &writer.token,
            serde_json::json!({"/private-folder":null}),
            Some("Private")
        )
        .await
        .unwrap()
        .status(),
        StatusCode::NOT_FOUND
    );
    let renamed: Vec<bruhs_core::linked_projects::Checkout> =
        read(&access.token).await.unwrap().json().await.unwrap();
    assert_eq!(renamed.len(), 2);
    assert!(renamed
        .iter()
        .all(|p| p.name == "Editor" && p.title.as_deref() == Some("Editor")));
    let both = serde_json::json!({(checkout.to_str().unwrap()):"Editor",(legacy.to_str().unwrap()):"Editor"});
    assert_eq!(
        post(&writer.token, both, None).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let reset: Vec<bruhs_core::linked_projects::Checkout> =
        read(&access.token).await.unwrap().json().await.unwrap();
    assert_eq!(
        reset.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["Legacy", "Workbench"]
    );
    assert!(reset.iter().all(|p| p.title.is_none()));
    runtime.revoke_access(&writer.grant.id).await.unwrap();
    assert_eq!(
        post(&writer.token, expected, Some("Editor"))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    runtime.revoke_access(&access.grant.id).await.unwrap();
    for token in [&access.token, &other.token] {
        assert_eq!(
            client
                .get(&url)
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    server.abort();
}

#[tokio::test]
#[expect(
    clippy::significant_drop_tightening,
    reason = "test runtime stays alive until the worker task is aborted"
)]
async fn paired_shortcut_grants_preserve_local_rules_and_enforce_access() {
    use bruhs_models::logic::keybindings::Keybinding;
    let root = bruhs_os::temp::tempdir().unwrap();
    let runtime = CoordinationRuntime::open(
        root.path().join("tasks.json"),
        Arc::new(bruhs_core::AppState::new()),
    )
    .await
    .unwrap();
    let owner = runtime.issue_access(AccessScope::Owner, 60).await.unwrap();
    let read = runtime
        .issue_access(AccessScope::Keybindings { editable: false }, 60)
        .await
        .unwrap();
    let write = runtime
        .issue_access(AccessScope::Keybindings { editable: true }, 60)
        .await
        .unwrap();
    let delivery = bruhs_core::delivery::DeliveryService::open(root.path().join("delivery"))
        .await
        .unwrap();
    let saved = root.path().join("state.json");
    let original = Keybinding {
        command: "settings.open".into(),
        key: "alt+8".into(),
        when: None,
    };
    std::fs::write(
        &saved,
        serde_json::to_vec(&serde_json::json!({"keybindings":[original],"keybinding_schema":1}))
            .unwrap(),
    )
    .unwrap();
    let app = remote_router_with_state(
        runtime.clone(),
        BoardLinks::new(delivery),
        Some(saved.clone()),
        None,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = bruhs_core::http_client::client();
    let url = format!("{base}/api/keybindings");
    let snapshot = http
        .get(&url)
        .bearer_auth(&read.token)
        .send()
        .await
        .unwrap()
        .json::<EnvironmentKeybindings>()
        .await
        .unwrap();
    assert!(!snapshot.editable && snapshot.rules.contains(&original));
    let changed = Keybinding {
        key: "alt+9".into(),
        ..original.clone()
    };
    let edit = KeybindingEdit::Upsert {
        rule: changed.clone(),
        replace: Some(original.clone()),
    };
    for bearer in [&read.token, &owner.token] {
        assert_eq!(
            http.post(&url)
                .bearer_auth(bearer)
                .json(&edit)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            http.post(format!("{url}/open"))
                .bearer_auth(bearer)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for path in ["tasks", "changes", "board"] {
        assert_eq!(
            http.get(format!("{base}/api/{path}"))
                .bearer_auth(&write.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    for _ in 0..2 {
        let saved = http
            .post(&url)
            .bearer_auth(&write.token)
            .json(&edit)
            .send()
            .await
            .unwrap()
            .json::<EnvironmentKeybindings>()
            .await
            .unwrap();
        assert!(saved.editable && !saved.rules.contains(&original));
        assert_eq!(saved.rules.iter().filter(|r| *r == &changed).count(), 1);
    }
    let disk = saved.with_file_name("keybindings.json");
    let saved = std::fs::read(&disk).unwrap();
    assert!(serde_json::from_slice::<Vec<Keybinding>>(&saved)
        .unwrap()
        .contains(&changed));
    runtime.revoke_access(&write.grant.id).await.unwrap();
    let remove = KeybindingEdit::Remove { rule: changed };
    assert_eq!(
        http.post(&url)
            .bearer_auth(&write.token)
            .json(&remove)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(std::fs::read(disk).unwrap(), saved);
    worker.abort();
}

#[tokio::test]
async fn remote_task_api_requires_auth_and_has_no_personal_or_credential_routes() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let runtime = CoordinationRuntime::open(
        root.path().join("tasks.json"),
        Arc::new(bruhs_core::AppState::new()),
    )
    .await
    .unwrap();
    let access = runtime.issue_access(AccessScope::Owner, 60).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let delivery = bruhs_core::delivery::DeliveryService::open(root.path().join("delivery"))
        .await
        .unwrap();
    let app = remote_router(runtime.clone(), BoardLinks::new(delivery));
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = bruhs_core::http_client::client();
    let manifest = client
        .get(format!("{base}/manifest.webmanifest"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        manifest.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/manifest+json"
    );
    let manifest = manifest.json::<serde_json::Value>().await.unwrap();
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(manifest["icons"][0]["src"], "/icon-512.png");
    assert_eq!(manifest["icons"][1]["src"], "/icon.svg");
    assert_eq!(manifest["icons"][1]["sizes"], "any");
    let svg = client.get(format!("{base}/icon.svg")).send().await.unwrap();
    assert_eq!(svg.headers()[header::CONTENT_TYPE], "image/svg+xml");
    assert!(svg.text().await.unwrap().starts_with("<svg "));
    let icon = client
        .get(format!("{base}/icon-512.png"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        icon.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/png"
    );
    // The board's web fonts load without a token and stay cacheable.
    let font = client
        .get(format!("{base}/fonts/MonaspaceNeonVariable.woff2"))
        .send()
        .await
        .unwrap();
    assert_eq!(font.status(), StatusCode::OK);
    assert_eq!(font.headers()[header::CONTENT_TYPE], "font/woff2");
    assert!(font.headers()[header::CACHE_CONTROL]
        .to_str()
        .unwrap()
        .contains("immutable"));
    assert!(font.bytes().await.unwrap().starts_with(b"wOF2"));
    assert_eq!(
        client
            .get(format!("{base}/api/tasks"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .get(format!("{base}/api/tasks"))
            .bearer_auth(&access.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .get(format!("{base}/api/tasks"))
            .bearer_auth(&access.token)
            .header(header::ORIGIN, "https://attacker.example")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        client
            .get(format!("{base}/api/board"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let board = client
        .get(format!("{base}/api/board"))
        .bearer_auth(&access.token)
        .send()
        .await
        .unwrap();
    assert_eq!(board.status(), StatusCode::OK);
    let board: TaskBoard = board.json().await.unwrap();
    assert!(board.cards.is_empty() && !board.refreshing);
    for path in [
        "/api/meetings",
        "/api/secrets",
        "/api/coordination/access",
        "/api/agent",
    ] {
        assert_eq!(
            client
                .get(format!("{base}{path}"))
                .bearer_auth(&access.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    runtime.revoke_access(&access.grant.id).await.unwrap();
    drop(runtime);
    assert_eq!(
        client
            .get(format!("{base}/api/tasks"))
            .bearer_auth(&access.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    server.abort();
}
