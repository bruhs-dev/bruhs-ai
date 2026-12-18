use super::*;
use serde_json::json;

fn parse_error(frame: &str) -> (Option<Value>, i32) {
    let (id, error) = JsonRpcRequest::parse(frame.as_bytes()).expect_err("must be rejected");
    let response = error.into_response(id.clone());
    (id, response.error.expect("error response").code)
}

#[test]
fn error_codes_are_the_json_rpc_numbers() {
    assert_eq!(ErrorCode::ParseError.code(), -32700);
    assert_eq!(ErrorCode::InvalidRequest.code(), -32600);
    assert_eq!(ErrorCode::MethodNotFound.code(), -32601);
    assert_eq!(ErrorCode::InvalidParams.code(), -32602);
    assert_eq!(ErrorCode::InternalError.code(), -32603);
}

#[test]
fn a_valid_request_parses_with_defaulted_params() {
    let request = JsonRpcRequest::parse(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap();
    assert_eq!(request.method, "ping");
    assert_eq!(request.id, Some(json!(1)));
    assert!(request.params.is_null());
}

#[test]
fn a_wrong_or_missing_jsonrpc_version_is_an_invalid_request_that_keeps_its_id() {
    for frame in [
        r#"{"jsonrpc":"1.0","id":7,"method":"ping"}"#,
        r#"{"jsonrpc":2,"id":7,"method":"ping"}"#,
        r#"{"id":7,"method":"ping"}"#,
    ] {
        assert_eq!(
            parse_error(frame),
            (Some(json!(7)), ErrorCode::InvalidRequest.code()),
            "{frame}"
        );
    }
}

#[test]
fn json_that_is_not_a_request_object_is_invalid_not_a_parse_error() {
    for frame in [
        r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
        r#"{"jsonrpc":"2.0","id":1}"#,
        "42",
    ] {
        assert_eq!(
            parse_error(frame).1,
            ErrorCode::InvalidRequest.code(),
            "{frame}"
        );
    }
}

#[test]
fn text_that_is_not_json_is_a_parse_error() {
    assert_eq!(
        parse_error("{nope"),
        (None, ErrorCode::ParseError.code()),
        "truncated JSON"
    );
}

#[test]
fn tool_content_serializes_the_mcp_text_shape() {
    assert_eq!(
        serde_json::to_value(ToolResult::err("boom")).unwrap(),
        json!({"content":[{"type":"text","text":"boom"}],"isError":true})
    );
    assert_eq!(
        serde_json::to_value(ToolResult::ok("fine")).unwrap(),
        json!({"content":[{"type":"text","text":"fine"}]})
    );
}

#[test]
fn moved_tool_results_preserve_all_content_and_optional_error_flags() {
    for flag in [None, Some(false), Some(true)] {
        for count in [0, 1, 2] {
            let result = ToolResult {
                content: (0..count)
                    .map(|index| ToolContent {
                        content_type: ContentType::Text,
                        text: format!("{index}: ΟΣ Café 👩🏽‍💻 \"quoted\"\n\\\0"),
                    })
                    .collect(),
                is_error: flag,
            };
            let expected = serde_json::to_value(&result).expect("reference result");
            let moved = result.into_value();
            assert_eq!(moved, expected);
            assert_eq!(
                serde_json::to_vec(&moved).expect("moved bytes"),
                serde_json::to_vec(&expected).expect("reference bytes")
            );
        }
    }
}

#[test]
fn moving_a_tool_result_reuses_the_large_text_allocation() {
    let text = "large result ΟΣ Café 👩🏽‍💻 ".repeat(100_000);
    let original = text.as_ptr();
    let value = ToolResult::ok(text).into_value();
    assert_eq!(
        value["content"][0]["text"].as_str().expect("text").as_ptr(),
        original
    );
}
