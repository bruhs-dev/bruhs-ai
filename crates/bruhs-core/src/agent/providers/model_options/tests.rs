use super::*;
#[test]
fn claude_model_options_merge_into_lean_settings_and_set_the_context_window() {
    let mut request = claude_sdk_rs::QueryOptions::new("draft");
    request.model = Some("claude-sonnet-4-6".into());
    request.settings = Some(r#"{"permissions":{"deny":["existing"]},"hooks":{}}"#.into());
    let values = serde_json::from_value(
        serde_json::json!({"effort":"high","context_window":"1m","thinking":"off"}),
    )
    .unwrap();
    apply_claude(&mut request, &values);
    apply_claude(&mut request, &values);
    assert_eq!(request.model.as_deref(), Some("claude-sonnet-4-6[1m]"));
    assert_eq!(request.effort.as_deref(), Some("high"));
    assert_eq!(
        serde_json::from_str::<Value>(request.settings.as_deref().unwrap()).unwrap(),
        serde_json::json!({"permissions":{"deny":["existing"]},"hooks":{},"alwaysThinkingEnabled":false})
    );
}
