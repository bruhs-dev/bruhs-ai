use super::*;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn review(name: &str, value: Value) -> MobilePermission {
    project(
        "review-id",
        17,
        HASH,
        name,
        Some(&serde_json::to_string_pretty(&value).unwrap()),
    )
    .unwrap()
}

fn delivery(log: &Arc<Mutex<Vec<bool>>>) -> Respond<bool> {
    let log = log.clone();
    Arc::new(move |allow| {
        log.lock().unwrap().push(allow);
        Box::pin(std::future::ready(!allow))
    })
}

#[test]
fn phone_tool_shows_full_compact_json_and_preserves_delivery_failure() {
    let input = json!({
        "command": "synthetic  \"two words\"  中文",
        "nested": {"mode":"write","target":"specific recipient"},
        "flags": [true,42,null]
    });
    let projected = review("Bash", input.clone());
    assert_eq!(projected.tool, "Bash");
    assert_eq!(projected.input, input.to_string());
    assert_eq!(projected.request_id, "review-id");
    assert_eq!(projected.review_hash, HASH);
    assert_eq!(projected.turn_generation, 17);
    assert!(projected.can_allow);
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut future = respond(&projected, MobileDecision::Allow, &delivery(&log)).unwrap();
    assert!(
        log.lock().unwrap().is_empty(),
        "delivery must wait for a poll"
    );
    assert_eq!(
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(false)
    );
    assert_eq!(*log.lock().unwrap(), [true]);
}

#[test]
fn phone_tool_budget_counts_compact_bytes_including_the_last_argument() {
    let overhead = json!({"file_path":""}).to_string().len();
    let mut path = "a".repeat(TEXT_BYTES - overhead - 4);
    path.push('🍊');
    let exact = review("Read", json!({"file_path":path}));
    assert_eq!(exact.input.len(), TEXT_BYTES);
    assert!(exact.can_allow);
    assert!(exact.input.ends_with("🍊\"}"));
    path.push('x');
    let large = review("Read", json!({"file_path":path}));
    let giant = review("Read", json!({"file_path":"x".repeat(REQUEST_BYTES)}));
    let name = review(
        &format!("{}🍊", "a".repeat(127)),
        json!({"file_path":"small"}),
    );
    let log = Arc::new(Mutex::new(Vec::new()));
    let deliver = delivery(&log);
    let omitted = project("review", 1, HASH, "Read", None).unwrap();
    for projected in [&large, &giant, &name, &omitted] {
        assert!(!projected.can_allow);
        assert!(projected.input.len() <= TEXT_BYTES && projected.tool.len() <= 128);
        assert!(respond(projected, MobileDecision::Allow, &deliver).is_none());
    }
    assert!(log.lock().unwrap().is_empty());
    let mut denied = respond(&large, MobileDecision::Deny, &deliver).unwrap();
    assert_eq!(
        denied
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(true)
    );
    assert_eq!(*log.lock().unwrap(), [false]);
}

#[test]
fn phone_tool_sanitizes_spoofed_labels_and_input_without_authorizing_them() {
    let spoofed = review("Read\nAllowed", json!({"file_path":"ok"}));
    assert!(!spoofed.can_allow);
    assert_eq!(spoofed.tool, "Read\\nAllowed");
    for hidden in ['\u{202e}', '\u{200b}', '\u{2028}', '\u{feff}'] {
        let input = review("Read", json!({"file_path":format!("before{hidden}after")}));
        assert!(!input.can_allow);
        assert!(!input.input.contains(hidden));
        assert!(input.input.contains("before") && input.input.contains("after"));
    }
}

#[test]
fn phone_tool_omits_unaddressable_requests_questions_and_sensitive_fields() {
    assert!(!review("Bash", json!({})).can_allow);
    for id in ["", "  ", "id\t", "id\u{202e}", &"a".repeat(129)] {
        assert!(project(id, 1, HASH, "Tool", Some("{}")).is_none());
    }
    for hash in ["", "short", &"z".repeat(64)] {
        assert!(project("id", 1, hash, "Tool", Some("{}")).is_none());
    }
    for tool in ["", "  ", user_question::TOOL_NAME, "ProvideCredential"] {
        assert!(project("id", 1, HASH, tool, Some("{}")).is_none());
    }
    for key in ["Authorization", "access_token", "X-API-Key", "password"] {
        let payload = json!({"nested":[{(key):"REDACTION_CANARY"}]});
        assert!(project("id", 1, HASH, "Tool", Some(&payload.to_string())).is_none());
    }
}

#[test]
fn phone_tool_never_collapses_duplicate_or_malformed_fields_into_a_safe_preview() {
    for input in [
        r#"{"command":"bad\u0000input"}"#,
        "null",
        "42",
        "[]",
        "{",
        "{} trailing",
        r#"{"command":"a","command":"b"}"#,
        r#"{"nested":[{"key1":1,"key1":2}]}"#,
        r#"{"command":"a","\u0063ommand":"b"}"#,
    ] {
        assert!(project("review", 1, HASH, "Bash", Some(input)).is_none());
    }
}
