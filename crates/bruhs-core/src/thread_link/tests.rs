use super::*;

const WAIT: Duration = Duration::from_secs(5);

struct Turn {
    links: ThreadLinks,
    thread_id: ThreadId,
    scope: Arc<ThreadScope>,
    events: mpsc::Receiver<OrchestratorEvent>,
    // Keeps the turn's stream open, as the producer task does.
    _tx: mpsc::Sender<OrchestratorEvent>,
}

fn turn() -> Turn {
    turn_in(ThreadLinks::default())
}

fn turn_in(links: ThreadLinks) -> Turn {
    let thread_id = ThreadId::new_v4();
    let (tx, events) = mpsc::channel(16);
    let scope = links.turn(thread_id.clone(), &tx, false);
    Turn {
        links,
        thread_id,
        scope,
        events,
        _tx: tx,
    }
}

async fn next_request(events: &mut mpsc::Receiver<OrchestratorEvent>) -> ThreadRequest {
    match tokio::time::timeout(WAIT, events.recv()).await {
        Ok(Some(OrchestratorEvent::Query(QueryEvent::ThreadRequest(request)))) => request,
        other => panic!("expected a thread request, got {other:?}"),
    }
}

fn read(thread_id: &str) -> ThreadOperation {
    ThreadOperation::Read {
        thread_id: thread_id.into(),
        limit: None,
    }
}

fn message(text: &str) -> ThreadOperation {
    ThreadOperation::Message {
        thread_id: None,
        title: None,
        message: text.into(),
        wait: false,
        role: None,
    }
}

fn waiting(text: &str) -> ThreadOperation {
    ThreadOperation::Message {
        thread_id: None,
        title: None,
        message: text.into(),
        wait: true,
        role: None,
    }
}

#[tokio::test]
async fn whiteboard_only_turns_hide_and_refuse_thread_tools() {
    let mut turn = turn();
    let broker = turn.scope.start(false, true).await.unwrap();
    let connection = broker.connection.clone();
    assert_eq!(
        tools(&connection)["tools"],
        json!(whiteboards::tools(false))
    );
    assert!(!call(&connection, ThreadOperation::List).await.unwrap().ok);
    assert!(turn.events.try_recv().is_err());

    let asked = tokio::spawn(async move {
        call(
            &connection,
            ThreadOperation::Whiteboard {
                turn_id: String::new(),
                request: bruhs_models::whiteboard::BoardRequest::List,
            },
        )
        .await
    });
    let request = next_request(&mut turn.events).await;
    turn.links
        .resolve(&turn.thread_id, &request.id, ThreadReply::ok("boards"))
        .unwrap();
    assert!(asked.await.unwrap().unwrap().ok);
}

#[tokio::test]
async fn the_app_answers_a_request_once_and_only_for_its_own_thread() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let connection = broker.connection.clone();
    let asked = tokio::spawn(async move { call(&connection, read("abcd1234")).await });
    let request = next_request(&mut turn.events).await;
    assert_eq!(request.thread_id, turn.thread_id);
    assert_eq!(request.operation, read("abcd1234"));
    assert_eq!(
        turn.links
            .resolve(&ThreadId::new_v4(), &request.id, ThreadReply::ok("other")),
        Err(ThreadLinkError::NotPending)
    );
    turn.links
        .resolve(&turn.thread_id, &request.id, ThreadReply::ok("transcript"))
        .unwrap();
    let reply = tokio::time::timeout(WAIT, asked)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reply, ThreadReply::ok("transcript"));
    assert_eq!(
        turn.links
            .resolve(&turn.thread_id, &request.id, ThreadReply::ok("again")),
        Err(ThreadLinkError::NotPending)
    );
    assert!(turn.links.lock().is_empty());
}

#[tokio::test]
async fn overlapping_calls_are_answered_independently() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let calls: Vec<_> = ["one", "two"]
        .into_iter()
        .map(|id| {
            let connection = broker.connection.clone();
            tokio::spawn(async move { call(&connection, read(id)).await })
        })
        .collect();
    let first = next_request(&mut turn.events).await;
    let second = next_request(&mut turn.events).await;
    // Answered in the opposite order to prove neither blocks the other.
    for request in [&second, &first] {
        let ThreadOperation::Read { thread_id, .. } = &request.operation else {
            panic!("expected a read");
        };
        turn.links
            .resolve(&turn.thread_id, &request.id, ThreadReply::ok(thread_id))
            .unwrap();
    }
    let mut replies = Vec::new();
    for call in calls {
        replies.push(call.await.unwrap().unwrap().text);
    }
    assert_eq!(replies, ["one", "two"]);
}

#[tokio::test]
async fn a_bad_token_an_invalid_operation_and_a_read_only_write_never_reach_the_app() {
    let mut turn = turn();
    let broker = turn.scope.start(true, false).await.unwrap();
    let mut forged = broker.connection.clone();
    forged.token = "0".repeat(forged.token.len());
    assert_eq!(
        call(&forged, ThreadOperation::List).await.unwrap().text,
        "Unauthorized."
    );
    let invalid = call(&broker.connection, read(" ")).await.unwrap();
    assert!(!invalid.ok && invalid.text.contains("thread_id is empty"));
    let refused = call(&broker.connection, message("hi")).await.unwrap();
    assert!(!refused.ok && refused.text.contains("read-only"));
    assert!(turn.events.try_recv().is_err());
}

#[tokio::test]
async fn ending_the_turn_ends_its_pending_calls_and_refuses_new_ones() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let connection = broker.connection.clone();
    let asked = tokio::spawn(async move { call(&connection, ThreadOperation::List).await });
    let request = next_request(&mut turn.events).await;
    let guard = turn.scope.guard();
    drop(guard);
    assert_eq!(
        turn.links
            .resolve(&turn.thread_id, &request.id, ThreadReply::ok("late")),
        Err(ThreadLinkError::NotPending)
    );
    // The listener is gone or the call is refused; either way no answer.
    let late = tokio::time::timeout(WAIT, asked).await.unwrap().unwrap();
    assert!(late.map_or(true, |reply| !reply.ok));
    assert!(!turn.scope.request(ThreadOperation::List).await.ok);
    assert!(turn.links.lock().is_empty());
}

#[tokio::test]
async fn a_cancelled_tool_call_withdraws_its_request() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let connection = broker.connection.clone();
    let asked = tokio::spawn(async move { call(&connection, ThreadOperation::List).await });
    let request = next_request(&mut turn.events).await;
    asked.abort();
    tokio::time::timeout(WAIT, async {
        while turn.links.lock().contains_key(&request.id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_app_that_never_answers_ends_the_call_with_a_reason() {
    let mut turn = turn();
    let scope = turn.scope.clone();
    let asked = tokio::spawn(async move { scope.request(ThreadOperation::List).await });
    let _request = next_request(&mut turn.events).await;
    let reply = asked.await.unwrap();
    assert!(!reply.ok && reply.text.contains("did not answer"));
    assert!(turn.links.lock().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_waiting_call_is_held_past_the_ordinary_deadline_only_where_the_app_can_wait() {
    let mut turn = turn_in(ThreadLinks::default().with_waits(true));
    let scope = turn.scope.clone();
    let asked = tokio::spawn(async move { scope.request(waiting("sum")).await });
    let request = next_request(&mut turn.events).await;
    tokio::time::sleep(ANSWER * 10).await;
    assert!(!asked.is_finished(), "the call must still be held");
    turn.links
        .resolve(&turn.thread_id, &request.id, ThreadReply::ok("4"))
        .unwrap();
    assert_eq!(asked.await.unwrap(), ThreadReply::ok("4"));

    // Never answered: it ends after the wait, saying the message went out.
    let scope = turn.scope.clone();
    let asked = tokio::spawn(async move { scope.request(waiting("sum")).await });
    let _request = next_request(&mut turn.events).await;
    let reply = asked.await.unwrap();
    assert!(!reply.ok && reply.text.contains("No reply after an hour"));

    // An app that cannot wait answers at once, so the short deadline holds.
    let mut turn = self::turn();
    let scope = turn.scope.clone();
    let asked = tokio::spawn(async move { scope.request(waiting("sum")).await });
    let _request = next_request(&mut turn.events).await;
    let reply = asked.await.unwrap();
    assert!(!reply.ok && reply.text.contains("did not answer"));
}

#[tokio::test]
async fn wait_is_offered_and_passed_on_only_where_the_app_can_wait() {
    for can_wait in [true, false] {
        let mut turn = turn_in(ThreadLinks::default().with_waits(can_wait));
        let broker = turn.scope.start(false, false).await.unwrap();
        assert_eq!(broker.connection.can_wait, can_wait);
        let listed = tools(&broker.connection);
        let send = &listed["tools"][2];
        assert_eq!(send["name"], WRITE_TOOL);
        assert_eq!(
            send["inputSchema"]["properties"]["wait"].is_object(),
            can_wait
        );
        assert_eq!(
            send["description"]
                .as_str()
                .unwrap()
                .contains("unless wait is true"),
            can_wait
        );
        for read in [&listed["tools"][0], &listed["tools"][1]] {
            assert_eq!(read["annotations"]["readOnlyHint"], true);
        }
        let connection = broker.connection.clone();
        let called = tokio::spawn(async move {
            call_tool(
                &connection,
                &json!({"name": "message_thread", "arguments": {"message": "hi", "wait": true}}),
            )
            .await
        });
        let request = next_request(&mut turn.events).await;
        assert_eq!(request.operation.waits(), can_wait);
        turn.links
            .resolve(&turn.thread_id, &request.id, ThreadReply::ok("done"))
            .unwrap();
        assert_eq!(called.await.unwrap()["isError"], false);
    }
    // A read-only turn never waits, whatever the app can do.
    let turn = turn_in(ThreadLinks::default().with_waits(true));
    assert!(
        !turn
            .scope
            .start(true, false)
            .await
            .unwrap()
            .connection
            .can_wait
    );
}

#[tokio::test]
async fn the_helper_lists_tools_by_access_and_runs_calls_side_by_side() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let connection = broker.connection.clone();
    let (client, server) = tokio::io::duplex(MAX_FRAME_BYTES);
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut responses = BufReader::new(client_read).lines();
    let helper = tokio::spawn(async move {
        let (input, mut output) = tokio::io::split(server);
        serve(input, &mut output, &connection).await
    });
    let mut next = async || -> Value {
        let line = tokio::time::timeout(WAIT, responses.next_line())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        serde_json::from_str(&line).unwrap()
    };
    client_write
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
        .await
        .unwrap();
    let listed = next().await;
    let names: Vec<_> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_threads",
            "read_thread",
            "message_thread",
            "message_bruh",
            "list_whiteboards",
            "read_whiteboard",
            "whiteboard_proposal_status",
            "propose_whiteboard"
        ]
    );

    // Two calls, then a ping that must not wait for either.
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"read_thread\",\"arguments\":{\"thread_id\":\"abcd1234\",\"limit\":3}}}\n{\"jsonrpc\":\"2.0\",\"id\":\"m\",\"method\":\"tools/call\",\"params\":{\"name\":\"message_thread\",\"arguments\":{\"message\":\"hi\",\"title\":\"T\"}}}\n{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n").await.unwrap();
    assert_eq!(next().await["id"], 3);
    for _ in 0..2 {
        let request = next_request(&mut turn.events).await;
        let (text, ok) = match &request.operation {
            ThreadOperation::Read { thread_id, limit } => {
                assert_eq!((thread_id.as_str(), *limit), ("abcd1234", Some(3)));
                ("read it", true)
            }
            ThreadOperation::Message { title, message, .. } => {
                assert_eq!((title.as_deref(), message.as_str()), (Some("T"), "hi"));
                ("not sent", false)
            }
            ThreadOperation::List
            | ThreadOperation::Whiteboard { .. }
            | ThreadOperation::MessageBruh { .. } => {
                panic!("unexpected operation")
            }
        };
        turn.links
            .resolve(
                &turn.thread_id,
                &request.id,
                ThreadReply {
                    ok,
                    text: text.into(),
                },
            )
            .unwrap();
    }
    let mut results = [next().await, next().await];
    results.sort_by_key(|result| result["id"].is_string());
    assert_eq!(results[0]["id"], 2);
    assert_eq!(results[0]["result"]["content"][0]["text"], "read it");
    assert_eq!(results[0]["result"]["isError"], false);
    assert_eq!(results[1]["id"], "m");
    assert_eq!(results[1]["result"]["isError"], true);

    // Bad arguments and unknown tools are tool errors, not app requests.
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"read_thread\",\"arguments\":{\"thread_id\":\"a\",\"extra\":1}}}\n").await.unwrap();
    let invalid = next().await;
    assert_eq!(invalid["result"]["isError"], true);
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"delete_thread\"}}\nnot json\n").await.unwrap();
    let mut rest = [next().await, next().await];
    rest.sort_by_key(|response| response["id"].is_null());
    assert_eq!(
        rest[0]["result"]["content"][0]["text"],
        "Unknown thread tool."
    );
    assert_eq!(rest[1]["error"]["code"], -32700);
    assert!(turn.events.try_recv().is_err());

    client_write.shutdown().await.unwrap();
    tokio::time::timeout(WAIT, helper)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_read_only_helper_neither_lists_nor_runs_the_write_tool() {
    let connection = Connection {
        port: 1,
        token: "test".into(),
        read_only: true,
        whiteboards_only: false,
        can_wait: false,
    };
    let listed = handle(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        &connection,
    )
    .unwrap();
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 5);
    let result = call_tool(
        &connection,
        &json!({"name": "message_thread", "arguments": {"message": "hi"}}),
    )
    .await;
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"][0]["text"], "Unknown thread tool.");
}

#[tokio::test]
async fn message_bruh_is_offered_only_where_the_turn_may_write() {
    let bruh = |wait: bool| ThreadOperation::MessageBruh {
        name_or_id: "Bo".into(),
        message: "check".into(),
        wait,
        caller_full_access: false,
    };
    for can_wait in [true, false] {
        let mut turn = turn_in(ThreadLinks::default().with_waits(can_wait));
        let broker = turn.scope.start(false, false).await.unwrap();
        let listed = tools(&broker.connection);
        let send = listed["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == BRUH_TOOL)
            .expect("a writing turn gets message_bruh");
        assert_eq!(
            send["inputSchema"]["required"],
            json!(["name_or_id", "message"])
        );
        assert_eq!(
            send["inputSchema"]["properties"]["wait"].is_object(),
            can_wait
        );
        assert!(send["description"]
            .as_str()
            .unwrap()
            .starts_with("Hand work to a bruh, an always-on agent from list_threads, by name."));
        assert!(send.get("annotations").is_none());
        let ending = if can_wait {
            "never comes back here, so use wait when you need the answer."
        } else {
            "never comes back here, so never wait or poll for it."
        };
        assert!(send["description"].as_str().unwrap().ends_with(ending));

        // The helper relays it, with wait only where the app can wait.
        let connection = broker.connection.clone();
        let called = tokio::spawn(async move {
            call_tool(
                    &connection,
                    &json!({"name": "message_bruh", "arguments": {"name_or_id": "Bo", "message": "check", "wait": true}}),
                )
                .await
        });
        let request = next_request(&mut turn.events).await;
        assert_eq!(request.operation, bruh(can_wait));
        turn.links
            .resolve(&turn.thread_id, &request.id, ThreadReply::ok("Sent to Bo."))
            .unwrap();
        let result = called.await.unwrap();
        assert_eq!(result["isError"], false);
        assert_eq!(result["content"][0]["text"], "Sent to Bo.");
    }

    // A read-only turn neither lists nor relays it, and its broker
    // refuses one sent straight to it.
    let mut turn = turn_in(ThreadLinks::default().with_waits(true));
    let broker = turn.scope.start(true, false).await.unwrap();
    assert!(tools(&broker.connection)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|tool| tool["name"] != BRUH_TOOL));
    let result = call_tool(
        &broker.connection,
        &json!({"name": "message_bruh", "arguments": {"name_or_id": "Bo", "message": "check"}}),
    )
    .await;
    assert_eq!(result["content"][0]["text"], "Unknown thread tool.");
    let refused = call(&broker.connection, bruh(false)).await.unwrap();
    assert!(!refused.ok);
    assert_eq!(
            refused.text,
            "Not sent: this turn is read-only. The user can allow edits to let it message other threads."
        );
    assert!(turn.events.try_recv().is_err());

    // Codex lists it, approved, only when the turn may write.
    for read_only in [false, true] {
        let turn = turn_in(ThreadLinks::default());
        let broker = turn.scope.start(read_only, false).await.unwrap();
        let mut options = ProviderQueryOptions::Codex(codex_sdk_rs::QueryOptions::new("hello"));
        broker.configure(&mut options).unwrap();
        let ProviderQueryOptions::Codex(options) = options else {
            panic!("expected Codex");
        };
        assert_eq!(
            options.config[0]
                .value()
                .contains("message_bruh = { approval_mode = \"approve\" }"),
            !read_only
        );
    }

    // Claude never preapproves it: it follows the turn's permission mode.
    let turn = turn_in(ThreadLinks::default());
    let broker = turn.scope.start(false, false).await.unwrap();
    let mut options = ProviderQueryOptions::Claude(claude_sdk_rs::QueryOptions::new("hello"));
    broker.configure(&mut options).unwrap();
    let ProviderQueryOptions::Claude(claude) = options else {
        panic!("expected Claude");
    };
    let claude_sdk_rs::Tools::Allow(allowed) = &claude.tools else {
        panic!("expected an allow list");
    };
    assert!(!allowed.iter().any(|tool| tool.ends_with("message_bruh")));
}

#[tokio::test]
async fn message_bruh_carries_the_turns_own_access_whatever_the_model_sends() {
    for (full_access, sent) in [(false, true), (true, false), (false, false)] {
        let links = ThreadLinks::default();
        let thread_id = ThreadId::new_v4();
        let (tx, mut events) = mpsc::channel(16);
        let scope = links.turn(thread_id.clone(), &tx, full_access);
        let broker = scope.start(false, false).await.unwrap();
        let connection = broker.connection.clone();
        let called = tokio::spawn(async move {
            call_tool(
                    &connection,
                    &json!({"name": "message_bruh", "arguments": {"name_or_id": "Bo", "message": "check", "caller_full_access": sent}}),
                )
                .await
        });
        let request = next_request(&mut events).await;
        assert_eq!(
            request.operation,
            ThreadOperation::MessageBruh {
                name_or_id: "Bo".into(),
                message: "check".into(),
                wait: false,
                caller_full_access: full_access,
            },
            "a {full_access} turn whose model sent {sent}"
        );
        links
            .resolve(&thread_id, &request.id, ThreadReply::ok("Sent."))
            .unwrap();
        assert_eq!(called.await.unwrap()["isError"], false);
    }
}

#[tokio::test]
async fn the_helper_withdraws_a_call_the_client_cancels() {
    let mut turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let connection = broker.connection.clone();
    let (client, server) = tokio::io::duplex(MAX_FRAME_BYTES);
    let (_client_read, mut client_write) = tokio::io::split(client);
    let helper = tokio::spawn(async move {
        let (input, mut output) = tokio::io::split(server);
        serve(input, &mut output, &connection).await
    });
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"name\":\"list_threads\"}}\n").await.unwrap();
    let request = next_request(&mut turn.events).await;
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":7}}\n").await.unwrap();
    tokio::time::timeout(WAIT, async {
        while turn.links.lock().contains_key(&request.id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    client_write.shutdown().await.unwrap();
    tokio::time::timeout(WAIT, helper)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn configuration_joins_the_turns_other_servers_and_preapproves_only_reads() {
    let turn = turn();
    let broker = turn.scope.start(false, false).await.unwrap();
    let mut claude = claude_sdk_rs::QueryOptions::new("hello");
    claude.mcp_config =
        Some(json!({"mcpServers": {"bruhs_secrets": {"command": "x"}}}).to_string());
    claude.tools = claude_sdk_rs::Tools::Allow(vec!["mcp__bruhs_secrets__request_secret".into()]);
    let mut options = ProviderQueryOptions::Claude(claude);
    broker.configure(&mut options).unwrap();
    let ProviderQueryOptions::Claude(claude) = options else {
        panic!("expected Claude");
    };
    let config: Value = serde_json::from_str(claude.mcp_config.as_deref().unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["bruhs_secrets"]["command"], "x");
    assert_eq!(config["mcpServers"][SERVER]["args"][0], HELPER_FLAG);
    assert!(config["mcpServers"][SERVER]["env"][BROKER_ENV].is_string());
    assert_eq!(
        claude.tools,
        claude_sdk_rs::Tools::Allow(vec![
            "mcp__bruhs_secrets__request_secret".into(),
            "mcp__bruhs_threads__list_threads".into(),
            "mcp__bruhs_threads__read_thread".into(),
            "mcp__bruhs_threads__list_whiteboards".into(),
            "mcp__bruhs_threads__read_whiteboard".into(),
            "mcp__bruhs_threads__whiteboard_proposal_status".into(),
        ])
    );
    assert_eq!(claude.prompt, "hello");
    assert_eq!(claude.append_system_prompt, None);

    let mut bare = ProviderQueryOptions::Claude(claude_sdk_rs::QueryOptions::new("hello"));
    broker.configure(&mut bare).unwrap();
    let ProviderQueryOptions::Claude(bare) = bare else {
        panic!("expected Claude");
    };
    assert_eq!(
        bare.tools,
        claude_sdk_rs::Tools::Allow(vec![
            "mcp__bruhs_threads__list_threads".into(),
            "mcp__bruhs_threads__read_thread".into(),
            "mcp__bruhs_threads__list_whiteboards".into(),
            "mcp__bruhs_threads__read_whiteboard".into(),
            "mcp__bruhs_threads__whiteboard_proposal_status".into(),
        ])
    );
    let mut broken = claude_sdk_rs::QueryOptions::new("hello");
    broken.mcp_config = Some("[]".into());
    assert!(broker
        .configure(&mut ProviderQueryOptions::Claude(broken))
        .is_err());
}

#[tokio::test]
async fn codex_gets_the_write_tool_only_when_the_turn_may_write() {
    for read_only in [false, true] {
        let turn = turn();
        let broker = turn.scope.start(read_only, false).await.unwrap();
        let mut options = ProviderQueryOptions::Codex(codex_sdk_rs::QueryOptions::new("hello"));
        broker.configure(&mut options).unwrap();
        let ProviderQueryOptions::Codex(options) = options else {
            panic!("expected Codex");
        };
        assert_eq!(options.prompt, "hello");
        assert_eq!(options.config.len(), 1);
        assert_eq!(options.config[0].key(), "mcp_servers.bruhs_threads");
        let value = options.config[0].value();
        assert!(value.contains("required = true"));
        assert!(value.contains("tool_timeout_sec = 120,"));
        assert!(value.contains("read_thread = { approval_mode = \"approve\" }"));
        assert_eq!(value.contains("message_thread"), !read_only);
        assert!(!value.contains("default_tools_approval_mode"));
    }
}

#[tokio::test]
async fn codex_may_hold_a_waiting_call_past_its_own_tool_deadline() {
    let turn = turn_in(ThreadLinks::default().with_waits(true));
    let broker = turn.scope.start(false, false).await.unwrap();
    let mut options = ProviderQueryOptions::Codex(codex_sdk_rs::QueryOptions::new("hello"));
    broker.configure(&mut options).unwrap();
    let ProviderQueryOptions::Codex(options) = options else {
        panic!("expected Codex");
    };
    assert!(options.config[0]
        .value()
        .contains("tool_timeout_sec = 3660,"));
}
#[tokio::test]
async fn whiteboard_requests_get_broker_owned_turn_identity_and_read_only_turns_cannot_propose() {
    use bruhs_models::whiteboard::BoardRequest;
    let mut turn = turn();
    let scope = turn.scope.clone();
    let operation = ThreadOperation::Whiteboard {
        turn_id: "forged".into(),
        request: BoardRequest::List,
    };
    let asked = tokio::spawn(async move { scope.request(operation).await });
    let request = next_request(&mut turn.events).await;
    let ThreadOperation::Whiteboard { turn_id, .. } = &request.operation else {
        panic!("whiteboard request required")
    };
    assert_eq!(turn_id, &turn.scope.id);
    assert_ne!(turn_id, "forged");
    turn.links
        .resolve(&turn.thread_id, &request.id, ThreadReply::ok("shared only"))
        .unwrap();
    assert!(asked.await.unwrap().ok);
    let broker = turn.scope.start(true, false).await.unwrap();
    let reply = call(
        &broker.connection,
        ThreadOperation::Whiteboard {
            turn_id: String::new(),
            request: BoardRequest::Propose {
                board_id: bruhs_models::Uuid::new_v4().to_string(),
                base_revision: 0,
                description: "edit".into(),
                edits_json: r#"{"operations":[]}"#.into(),
            },
        },
    )
    .await
    .unwrap();
    assert!(!reply.ok);
    assert!(turn.events.try_recv().is_err());
    assert!(tools(&broker.connection)["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|tool| tool["name"] != "propose_whiteboard"));
}
