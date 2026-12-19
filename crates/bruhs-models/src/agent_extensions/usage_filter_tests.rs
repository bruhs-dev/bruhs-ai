use super::*;
use crate::agent::AgentProvider;

#[test]
fn malformed_filter_is_ignored_but_an_empty_include_matches_nothing() {
    let invalid: ExtensionConfig = serde_json::from_str(
        r#"{
            "usage_model_filter": {"include":[{"provider":"unknown","model":"m"}]},
            "prices":{"m":{"input_per_million":1,"output_per_million":2}}
        }"#,
    )
    .unwrap();
    assert!(invalid.usage_model_filter.is_none());
    assert!(invalid.prices.contains_key("m"));
    let empty: ExtensionConfig = serde_json::from_str(
        r#"{
            "usage_model_filter": {"include":[]}
        }"#,
    )
    .unwrap();
    assert!(!empty
        .usage_model_filter
        .unwrap()
        .allows(AgentProvider::Codex, "m"));
}
