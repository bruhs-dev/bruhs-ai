use super::*;

#[test]
fn plan_catalog_cannot_propose_or_approve() {
    let catalog = tools(true);
    let entries = catalog["tools"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["name"], "reactive_status");
    assert!(!tools(false).to_string().contains("decide_proposal"));
}

#[test]
fn conversational_setup_exposes_one_complete_automatic_read_only_proposal() {
    let catalog = tools(false);
    let propose = catalog["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "reactive_propose")
        .unwrap();
    let setup = &propose["inputSchema"]["properties"]["change"]["oneOf"][0];
    assert_eq!(setup["properties"]["type"]["const"], "save_automation");
    let properties = &setup["properties"]["automation"]["properties"];
    for component in ["agent", "source", "subscription"] {
        assert_eq!(
            properties[component]["properties"]["enabled"]["default"],
            true
        );
        assert!(properties[component]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("enabled")));
    }
    assert_eq!(
        properties["subscription"]["properties"]["auto_run"]["default"],
        true
    );
    assert!(properties["subscription"]["required"]
        .as_array()
        .unwrap()
        .contains(&json!("auto_run")));
    assert!(!propose.to_string().contains("decide_proposal"));
}

#[tokio::test]
async fn no_tool_can_submit_an_apply_command() {
    let response = call(
        &crate::http_client::client(),
        "http://127.0.0.1:1",
        false,
        &json!({"name":"reactive_apply","arguments":{}}),
    )
    .await;
    assert!(response.unwrap_err().to_string().contains("not available"));
}

#[test]
fn status_does_not_repeat_event_payloads_memory_or_full_outputs() {
    let snapshot = json!({"agents":[{"id":"a","name":"Agent","memory":"private memory","instructions":"long instructions"}],"events":[{"payload":"large scan"}],"runs":[{"id":"r","result":"x".repeat(16_000)}]});
    let status = status_projection(&snapshot);
    let text = status.to_string();
    assert!(!text.contains("private memory"));
    assert!(!text.contains("large scan"));
    assert!(text.len() < 2_000);
}

#[tokio::test]
async fn validation_messages_return_to_the_agent_without_an_opaque_status() {
    let server = bruhs_mock_http::MockServer::start().await;
    bruhs_mock_http::Mock::given(bruhs_mock_http::matchers::method("POST"))
        .respond_with(
            bruhs_mock_http::ResponseTemplate::new(400)
                .set_body_json(json!({"error":"Choose an existing absolute folder path."})),
        )
        .mount(&server)
        .await;
    let error=call(&crate::http_client::client(),&server.uri(),false,&json!({"name":"reactive_propose","arguments":{"change":{"type":"save_agent","agent":{"id":"a","name":"Agent","instructions":"Draft","memory":"","model":"sonnet","project_path":"missing","enabled":false}}}})).await.unwrap_err();
    assert!(error
        .to_string()
        .contains("Choose an existing absolute folder path"));
}

#[tokio::test]
async fn proposal_acknowledgment_does_not_dump_other_pending_changes() {
    let server = bruhs_mock_http::MockServer::start().await;
    let change = json!({"type":"set_memory","agent_id":"a","memory":"Owner-approved preference"});
    bruhs_mock_http::Mock::given(bruhs_mock_http::matchers::method("POST")).respond_with(bruhs_mock_http::ResponseTemplate::new(200).set_body_json(json!({"proposals":[{"id":"new","status":"pending","change":change.clone()},{"id":"old","status":"pending","change":{"type":"set_memory","agent_id":"b","memory":"x".repeat(16_000)}}]}))).mount(&server).await;
    let result = call(
        &crate::http_client::client(),
        &server.uri(),
        false,
        &json!({"name":"reactive_propose","arguments":{"change":change}}),
    )
    .await
    .unwrap();
    assert_eq!(result["proposal_id"], "new");
    assert!(result.to_string().len() < 512);
}

#[tokio::test]
async fn oversized_model_responses_fail_with_the_original_request_id() {
    let mut output = Vec::new();
    write(
        &mut output,
        &json!({"jsonrpc":"2.0","id":7,"result":{"text":"x".repeat(MAX_PAYLOAD_BYTES)}}),
    )
    .await
    .unwrap();
    let response: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(response["id"], 7);
    assert_eq!(response["error"]["code"], -32603);
    assert!(output.len() < MAX_PAYLOAD_BYTES);
}
