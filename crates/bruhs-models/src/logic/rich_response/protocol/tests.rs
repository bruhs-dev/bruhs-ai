use super::*;
#[test]
fn widget_identity_separates_scope_and_changed_source() {
    assert_eq!(
        widget_state_key("thread/a", "html"),
        widget_state_key("thread/a", "html")
    );
    assert_ne!(
        widget_state_key("thread/a", "html"),
        widget_state_key("thread/b", "html")
    );
    assert_ne!(
        widget_state_key("thread/a", "html"),
        widget_state_key("thread/a", "changed")
    );
}
#[test]
fn widgets_can_propose_only_a_reviewable_chat_draft() {
    let packet: WidgetMessage = serde_json::from_value(serde_json::json!({"bruhs":1,"nonce":"instance","type":"action","action":{"label":"Use selection","message":"Selected option A"}})).unwrap();
    assert!(matches!(packet.event, WidgetEvent::Action { .. }));
    assert!(serde_json::from_value::<WidgetMessage>(
        serde_json::json!({"bruhs":1,"nonce":"instance","type":"execute","command":"rm -rf /"})
    )
    .is_err());
}
