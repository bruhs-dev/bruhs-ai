use super::*;
use serde_json::json;

#[test]
fn app_actions_and_replies_keep_their_wire_names() {
    assert_eq!(json!(AppAction::SendAsOwner), json!("send_as_owner"));
    assert_eq!(
        serde_json::from_value::<AppAction>(json!("delivery")).unwrap(),
        AppAction::Delivery
    );
    let reply = AppResponse {
        status: 200,
        headers: BTreeMap::new(),
        body: json!({"ok": true}),
        truncated: false,
        note: None,
    };
    // The quiet fields stay off the wire, and an older reply still reads.
    assert_eq!(
        json!(reply),
        json!({"status": 200, "headers": {}, "body": {"ok": true}})
    );
    let old: AppResponse = serde_json::from_value(json!({"status": 404, "body": "gone"})).unwrap();
    assert_eq!((old.status, old.truncated, old.note), (404, false, None));
    assert!(RESPONSE_HEADERS
        .iter()
        .all(|h| *h == h.to_ascii_lowercase()));
    assert!(!RESPONSE_HEADERS.contains(&"set-cookie"));
}
