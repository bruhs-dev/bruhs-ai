use super::*;

/// Plan turns add the same instructions the broker adds, so the system
/// prompt Claude records on a thread's first request has them whichever
/// mode the thread starts in.
#[test]
fn plan_and_broker_turns_record_the_same_instructions() {
    let mut plan = claude_sdk_rs::QueryOptions::new("hi");
    plan.append_system_prompt = Some("meeting".into());
    let mut options = ProviderQueryOptions::Claude(plan);
    append_claude_instructions(&mut options);
    let ProviderQueryOptions::Claude(plan) = options else {
        panic!("expected Claude");
    };
    let prompt = plan.append_system_prompt.unwrap();
    assert!(prompt.starts_with("meeting\n") && prompt.ends_with(INSTRUCTIONS));
}

#[tokio::test]
async fn provider_configuration_carries_only_a_temporary_capability_and_narrow_request_approval() {
    let manager = SecretManager::new(SecretStore::in_memory());
    let (tx, _) = mpsc::channel(1);
    let scope = manager.turn(ThreadId::new_v4(), PathBuf::from("/tmp"), tx, false);
    let broker = scope.start().await.unwrap();
    let mut options = ProviderQueryOptions::Claude(claude_sdk_rs::QueryOptions::new("hello"));
    broker.configure(&mut options).unwrap();
    let ProviderQueryOptions::Claude(options) = options else {
        panic!("expected Claude");
    };
    assert_eq!(
        options.tools,
        claude_sdk_rs::Tools::Allow(vec![
            "mcp__bruhs_secrets__request_secret".into(),
            "mcp__bruhs_secrets__request_connection".into()
        ])
    );
    let config: Value = serde_json::from_str(options.mcp_config.as_ref().unwrap()).unwrap();
    assert!(config["mcpServers"]["bruhs_secrets"]["env"][BROKER_ENV]
        .as_str()
        .is_some());
    assert_eq!(
        config["mcpServers"]["bruhs_secrets"]["args"][0],
        "--secret-mcp"
    );
    let mut codex = ProviderQueryOptions::Codex(codex_sdk_rs::QueryOptions::new("hello"));
    broker.configure(&mut codex).unwrap();
    let ProviderQueryOptions::Codex(options) = codex else {
        panic!("expected Codex");
    };
    assert_eq!(options.config.len(), 1);
    assert_eq!(options.config[0].key(), "mcp_servers.bruhs_secrets");
    assert!(options.config[0].value().contains("required = true"));
    assert!(options.config[0]
        .value()
        .contains("request_secret = { approval_mode = \"approve\" }"));
    assert!(!options.config[0]
        .value()
        .contains("default_tools_approval_mode"));
    assert!(options.prompt.ends_with("hello"));
    scope.revoke();
}

#[tokio::test]
async fn stdio_cancel_and_eof_withdraw_pending_input_without_ending_the_turn() {
    for eof in [false, true] {
        let manager = SecretManager::new(SecretStore::in_memory());
        let directory = bruhs_os::temp::tempdir().unwrap();
        let (tx, mut events) = mpsc::channel(16);
        let scope = manager.turn(
            ThreadId::new_v4(),
            directory.path().into(),
            tx.clone(),
            false,
        );
        let broker = scope.start().await.unwrap();
        let connection = broker.connection.clone();
        let (client, server) = tokio::io::duplex(MAX_FRAME_BYTES);
        let (client_read, mut client_write) = tokio::io::split(client);
        let mut responses = BufReader::new(client_read);
        let helper = tokio::spawn(async move {
            let (input, mut output) = tokio::io::split(server);
            serve(input, &mut output, &connection, Offer::Thread).await
        });
        client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"request_secret\",\"arguments\":{\"name\":\"key\",\"reason\":\"test\",\"env_var\":\"KEY\",\"command\":[\"true\"]}}}\n").await.unwrap();
        let request = loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
                .await
                .unwrap()
                .unwrap();
            if let OrchestratorEvent::Query(QueryEvent::SecretRequest(request)) = event {
                break request;
            }
        };
        // The helper must remain responsive while its tool call waits on private input.
        client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":999}}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n").await.unwrap();
        let mut response = String::new();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            responses.read_line(&mut response),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&response).unwrap()["id"], 2);
        assert!(manager.lock().contains_key(&request.id));
        if eof {
            client_write.shutdown().await.unwrap();
        } else {
            client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":1}}\n").await.unwrap();
        }
        loop {
            let event = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
                .await
                .unwrap()
                .unwrap();
            if matches!(event, OrchestratorEvent::Query(QueryEvent::SecretResolved { ref id }) if id == &request.id)
            {
                break;
            }
        }
        assert!(
            scope.active.load(Ordering::Acquire),
            "only the tool call was cancelled"
        );
        assert!(matches!(
            manager
                .resolve(&request.thread_id, &request.id, SecretDecision::UseSaved)
                .await,
            Err(SecretError::NotPending)
        ));
        client_write.shutdown().await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), helper)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        scope.revoke();
    }
}

/// Ruling F27: a bruh's broker joins the turn's servers (its browser),
/// pre-approves only `request_secret`, adds no thread instructions and
/// keeps its token off Claude's command line; its helper offers only
/// `request_secret`.
#[tokio::test]
async fn a_bruh_broker_joins_the_turns_servers_and_keeps_its_token_off_the_command_line() {
    let manager = SecretManager::new(SecretStore::in_memory());
    let (tx, _) = mpsc::channel(1);
    let scope = manager.turn(ThreadId::new_v4(), PathBuf::from("/tmp"), tx, true);
    let mut broker = scope.start().await.unwrap();
    let token = broker.connection.token.clone();
    let home = bruhs_os::temp::tempdir().unwrap();
    let folder = home.path().join("credentials").join("brokers");
    let mut claude = claude_sdk_rs::QueryOptions::new("hello");
    claude.tools = claude_sdk_rs::Tools::Allow(vec!["Read".into()]);
    claude.mcp_config =
        Some(json!({"mcpServers": {"bruhs_workbench": {"command": "browser"}}}).to_string());
    let mut options = ProviderQueryOptions::Claude(claude);
    broker.configure_bruh(&mut options, &folder).unwrap();
    let ProviderQueryOptions::Claude(options) = options else {
        panic!("expected Claude");
    };
    assert_eq!(
        options.tools,
        claude_sdk_rs::Tools::Allow(vec![
            "Read".into(),
            bruhs_models::crew::BRUH_SECRET_TOOL.into()
        ])
    );
    assert_eq!(options.append_system_prompt, None);
    assert!(options.strict_mcp_config);
    let text = options.mcp_config.unwrap();
    assert!(
        !text.contains(&token),
        "the token rides on the command line"
    );
    let config: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        config["mcpServers"]["bruhs_workbench"]["command"],
        "browser"
    );
    let secrets = &config["mcpServers"]["bruhs_secrets"];
    assert_eq!(secrets["args"], json!(["--secret-mcp"]));
    assert!(secrets["env"].get(BROKER_ENV).is_none());
    let file = PathBuf::from(secrets["env"][BRUH_BROKER_FILE_ENV].as_str().unwrap());
    assert_eq!(file.parent(), Some(folder.as_path()));
    let stored: Connection = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(stored.token, token);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&file), mode(&folder)), (0o600, 0o700));
    }
    drop(broker);
    assert!(!file.exists(), "the file outlived its broker");
    // Minors: a looser folder is tightened, and a crashed process's file
    // is swept while a live one's stays.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        let dead = ended.id();
        ended.wait().unwrap();
        let stale = folder.join(broker_file_name(dead));
        let live = folder.join(broker_file_name(std::process::id()));
        for path in [&stale, &live] {
            std::fs::write(path, b"{}").unwrap();
        }
        let mut again = scope.start().await.unwrap();
        let mut options = ProviderQueryOptions::Claude(claude_sdk_rs::QueryOptions::new("hi"));
        again.configure_bruh(&mut options, &folder).unwrap();
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        assert!(!stale.exists() && live.exists());
        std::fs::remove_file(live).unwrap();
    }
    assert_eq!(broker_file_pid("broker-12-abc.json"), Some(12));
    assert_eq!(broker_file_pid("vault.json"), None);

    let ask = |method: &str, params: Value| {
        let frame = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let connection = stored.clone();
        async move {
            handle(
                &serde_json::to_vec(&frame).unwrap(),
                &connection,
                Offer::BruhKeys,
            )
            .await
            .unwrap()
        }
    };
    let list = ask("tools/list", json!({})).await;
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "request_secret");
    let init = ask("initialize", json!({})).await;
    assert!(init["result"].get("instructions").is_none());
    let connect = ask(
        "tools/call",
        json!({"name": "request_connection", "arguments": {
            "provider": "github", "reason": "r", "env_var": "GH_TOKEN", "command": ["gh"],
        }}),
    )
    .await;
    assert_eq!(connect["error"]["code"], -32602);
    scope.revoke();
}

#[tokio::test]
async fn mcp_exposes_only_the_private_operation_and_rejects_secret_arguments() {
    let connection = Connection {
        port: 1,
        token: "test".into(),
    };
    let list = handle(
        br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        &connection,
        Offer::Thread,
    )
    .await
    .unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 2);
    let response = handle(br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"request_secret","arguments":{"name":"key","reason":"test","env_var":"KEY","command":["true"],"value":"synthetic-private-value"}}}"#, &connection, Offer::Thread).await.unwrap();
    assert_eq!(response["result"]["isError"], true);
    assert!(!response.to_string().contains("synthetic-private-value"));
}
