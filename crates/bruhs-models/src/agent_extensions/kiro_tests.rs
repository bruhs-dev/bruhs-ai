use super::*;

#[test]
fn choices_key_agents_by_instance_and_efforts_by_model() {
    let mut choices = KiroChoices::default();
    choices.set("acp/kiro/claude-opus-5", true, Some("planner".into()));
    choices.set("acp/kiro/claude-opus-5", false, Some("max".into()));
    choices.set("codex/gpt-5", true, Some("ignored".into()));
    let saved = serde_json::to_value(&choices).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({
            "agents": { "kiro": "planner" },
            "efforts": { "acp/kiro/claude-opus-5": "max" }
        })
    );
    let other = choices.selection("acp/kiro/kimi-k3");
    assert_eq!(other.agent.as_deref(), Some("planner"));
    assert_eq!(other.effort, None);
    choices.set("acp/kiro/claude-opus-5", false, None);
    choices.set("acp/kiro/claude-opus-5", true, None);
    assert!(choices.is_empty());
    let old: KiroChoices = serde_json::from_str(r#"{"agents":{"k":"a"}}"#).unwrap();
    assert_eq!(old.selection("acp/k/m").agent.as_deref(), Some("a"));
}

#[test]
fn effort_levels_and_labels_follow_the_model() {
    assert_eq!(
        kiro_effort_levels("kimi-k3"),
        (&["low", "high", "max"][..], Some("max"))
    );
    assert_eq!(kiro_effort_levels("unknown"), (&[][..], None));
    assert_eq!(kiro_effort_label("xhigh"), "Extra High");
    assert_eq!(kiro_effort_label("other"), "other");
}
