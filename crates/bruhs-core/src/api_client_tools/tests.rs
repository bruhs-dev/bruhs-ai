use super::*;
#[test]
fn api_client_final_mcp_envelope_is_bounded_even_with_escaped_results_and_large_ids() {
    let response = ApiResponse {
        request_id: Uuid::nil(),
        status: 200,
        elapsed_ms: 0,
        size_bytes: 16314,
        headers: Vec::new(),
        body: "\\".repeat(16314),
        redacted: false,
    };
    assert_eq!(serde_json::to_vec(&response).unwrap().len(), PAYLOAD_BYTES);
    let state = json!({"state":"finished","id":Uuid::nil(),"response":response}).to_string();
    let frame = bounded_frame(
        json!({"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":state}]}}),
    )
    .unwrap();
    assert!(frame.len() <= 64 * 1024);
    let value: Value = serde_json::from_slice(&frame).unwrap();
    assert_eq!(value["result"]["isError"], true);
    let frame =
        bounded_frame(json!({"jsonrpc":"2.0","id":"x".repeat(64*1024),"result":{}})).unwrap();
    assert!(frame.len() <= 64 * 1024);
    assert!(serde_json::from_slice::<Value>(&frame).unwrap()["id"].is_null());
    assert_eq!(tools(false)["tools"].as_array().unwrap().len(), 1);
    assert!(!tools(false).to_string().contains("api_propose_request"));
}
