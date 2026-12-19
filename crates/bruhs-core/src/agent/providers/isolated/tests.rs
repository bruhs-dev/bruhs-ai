use super::*;

#[test]
fn writer_options_reach_each_isolated_provider() {
    let options: GenerationOptions =
            serde_json::from_value(serde_json::json!({"effort":"ultra","service_tier":"priority","cyber_access_program":"standard"}))
                .unwrap();
    let mut request = Instructions {
        text: "Write a title",
        think: false,
        generation: Some(&options),
    };
    let cwd = Path::new("/tmp/empty");
    let codex = codex_options("context", "gpt-6.1-sol", &request, cwd).unwrap();
    let config = |key| {
        codex
            .config
            .iter()
            .filter(|c| c.key() == key)
            .map(|c| c.value())
            .collect::<Vec<_>>()
    };
    assert!(codex.standard_cyber_access);
    assert_eq!(config("model_reasoning_effort"), [r#""ultra""#]);
    assert_eq!(config("service_tier"), [r#""priority""#]);
    let opus = serde_json::from_value(
        serde_json::json!({"effort":"xhigh","fast_mode":"on","ultracode":"on"}),
    )
    .unwrap();
    request.generation = Some(&opus);
    let result = claude_options("context", "claude-opus-4-8", &request, cwd);
    assert_eq!(result.effort.as_deref(), Some("xhigh"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(result.settings.as_deref().unwrap()).unwrap(),
        serde_json::json!({"fastMode":true,"ultracode":true})
    );
    let haiku = serde_json::from_value(serde_json::json!({"thinking":"off"})).unwrap();
    request.generation = Some(&haiku);
    let result = claude_options("context", "claude-haiku-4-5", &request, cwd);
    assert!(result.effort.is_none());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(result.settings.as_deref().unwrap()).unwrap(),
        serde_json::json!({"alwaysThinkingEnabled":false})
    );
}

#[test]
fn only_jobs_that_think_may_think() {
    let quiet = claude_options(
        "context",
        "claude-haiku-4-5",
        &Instructions {
            text: "x",
            think: false,
            generation: None,
        },
        Path::new("/tmp/empty"),
    );
    assert!(quiet
        .env
        .iter()
        .any(|(key, value)| key == "MAX_THINKING_TOKENS" && value == "0"));
    let thinking = claude_options(
        "context",
        "claude-haiku-4-5",
        &Instructions {
            text: "x",
            think: true,
            generation: None,
        },
        Path::new("/tmp/empty"),
    );
    assert!(!thinking
        .env
        .iter()
        .any(|(key, _)| key == "MAX_THINKING_TOKENS"));
}

#[test]
fn predictions_never_resume_a_session_or_load_project_configuration() {
    let claude = claude_options(
        "context",
        "claude-sonnet-4-6",
        &Instructions {
            text: "Predict the next message",
            think: true,
            generation: None,
        },
        Path::new("/tmp/empty"),
    );
    assert_eq!(claude.tools, claude_sdk_rs::Tools::None);
    assert_eq!(claude.setting_sources, Some(Vec::new()));
    assert!(claude.resume.is_none() && !claude.permission_prompts);
    assert!(
        !claude.persist_session,
        "predictions never accumulate saved sessions"
    );
    let codex = codex_options(
        "context",
        "gpt-6.1-sol",
        &Instructions {
            text: "Predict the next message",
            think: true,
            generation: None,
        },
        Path::new("/tmp/empty"),
    )
    .unwrap();
    assert_eq!(codex.session, codex_sdk_rs::Session::Ephemeral);
    assert!(codex.ignore_user_config && codex.ignore_rules);
    assert_eq!(
        codex.access,
        codex_sdk_rs::CodexAccess::Sandboxed {
            sandbox: codex_sdk_rs::SandboxMode::ReadOnly,
            approval: codex_sdk_rs::ApprovalPolicy::Never
        }
    );
}
