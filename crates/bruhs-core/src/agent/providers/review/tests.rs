use super::*;

#[test]
fn a_claude_review_is_lean_bounded_and_cannot_ask_for_writes() {
    let options = claude_review_options("p".into(), "/tmp", None);
    assert!(!options.permission_prompts, "nothing can be approved");
    assert_eq!(
        options.permission_mode,
        Some(claude_sdk_rs::PermissionMode::Default),
        "never bypass"
    );
    assert_eq!(options.max_turns, Some(SECOND_OPINION_MAX_TURNS));
    assert_eq!(options.setting_sources, Some(Vec::new()));
    let settings: serde_json::Value =
        serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    assert!(deny.contains(&"Edit".into()) && deny.contains(&"Write".into()));
    assert!(settings["permissions"].get("allow").is_none());
    assert_eq!(options.resume, None);
}

#[test]
fn a_codex_review_is_read_only_lean_and_not_saved() {
    let options = codex_review_options("p".into(), "/tmp", None);
    assert_eq!(options.session, Session::Ephemeral);
    assert!(options
        .config
        .iter()
        .any(|c| c.key() == "features.plugins" && c.value() == "false"));
    assert_eq!(
        options.access,
        CodexAccess::Sandboxed {
            sandbox: SandboxMode::ReadOnly,
            approval: ApprovalPolicy::Never,
        }
    );
    assert_eq!(options.model, None);
}

#[test]
fn a_review_runs_on_the_model_the_user_chose_for_it() {
    let claude = claude_review_options("p".into(), "/tmp", Some("claude-haiku-4-5"));
    assert_eq!(claude.model.as_deref(), Some("claude-haiku-4-5"));
    let default = claude_review_options("p".into(), "/tmp", None);
    assert_eq!(
        default.model.as_deref(),
        Some(bruhs_models::agent::DEFAULT_AGENT_MODEL)
    );
    let codex = codex_review_options("p".into(), "/tmp", Some("gpt-5.5"));
    assert_eq!(codex.model.as_deref(), Some("gpt-5.5"));
}
