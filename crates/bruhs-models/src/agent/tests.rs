#[test]
fn acp_runtime_selection_is_explicit() {
    assert_eq!(
        super::AgentProvider::for_model("acp/my-agent/default").as_str(),
        "acp"
    );
    assert!(super::custom_model_selection("acp/my-agent/default").is_some());
}
use super::*;

#[test]
fn explicit_provider_model_ids_route_before_model_family_names() {
    for (id, provider) in [
        ("cursor/claude-sonnet-4-6", "cursor"),
        ("antigravity/gemini-3.1-pro", "antigravity"),
        ("grok/default", "grok"),
        ("opencode/xai/grok-code-fast-1", "opencode"),
    ] {
        assert_eq!(provider_for_model_id(id).as_str(), provider, "{id}");
    }
}

#[test]
fn custom_models_keep_runtime_and_model_separate() {
    let model = custom_model_selection(" cursor/claude-sonnet-4-6 ").unwrap();
    assert_eq!(model.provider(), AgentProvider::Cursor);
    assert_eq!(
        model.provider().model_id(model.as_str()),
        "claude-sonnet-4-6"
    );
    assert_eq!(model_label(model.as_str()), "Cursor: Claude Sonnet 4.6");
    let model = custom_model_selection("opencode/local/qwen3-coder").unwrap();
    assert_eq!(
        model.provider().model_id(model.as_str()),
        "local/qwen3-coder"
    );
    for invalid in [
        "cursor/",
        "cursor/-flag",
        "cursor//model",
        "unknown/model",
        "grok",
        "opencode/foo;env",
        "grok/a b",
    ] {
        assert!(custom_model_selection(invalid).is_none(), "{invalid}");
    }
}

#[test]
fn codex_default_is_described_as_read_only() {
    let codex = PermissionMode::Default.description(Some(AgentProvider::Codex));
    assert!(codex.contains("Read only"), "{codex}");
    let claude = PermissionMode::Default.description(Some(AgentProvider::Claude));
    assert_eq!(claude, "Ask before edits and commands");
    let any = PermissionMode::Default.description(None);
    assert!(any.contains("Codex is read only"), "{any}");
}

#[test]
fn every_mode_has_a_description_for_every_provider() {
    for &mode in PermissionMode::all() {
        for provider in [
            None,
            Some(AgentProvider::Claude),
            Some(AgentProvider::Codex),
        ] {
            assert!(!mode.description(provider).is_empty());
        }
    }
}

#[test]
fn only_codex_default_gets_the_read_only_chip_hint() {
    let hint = PermissionMode::Default.chip_title(AgentProvider::Codex);
    assert!(hint.contains("Accept edits"), "{hint}");
    for &mode in PermissionMode::all() {
        assert_eq!(mode.chip_title(AgentProvider::Claude), "Access mode");
        if mode != PermissionMode::Default {
            assert_eq!(mode.chip_title(AgentProvider::Codex), "Access mode");
        }
    }
}

#[test]
fn permission_mode_next_cycles_in_display_order() {
    let all = PermissionMode::all();
    for (index, mode) in all.iter().enumerate() {
        assert_eq!(mode.next(), all[(index + 1) % all.len()]);
    }
}

#[test]
fn model_ids_accept_catalog_ids_and_aliases_but_not_flags() {
    for model in MODEL_CATALOG {
        assert_eq!(model.id.parse::<ModelId>().unwrap().as_str(), model.id);
    }
    for id in [
        "opus",
        "opus[1m]",
        "claude-sonnet-4-20250514",
        "gpt-5.3-codex",
        "o3",
    ] {
        assert!(id.parse::<ModelId>().is_ok(), "{id}");
    }
    assert_eq!("".parse::<ModelId>(), Err(ModelIdError::Empty));
    assert_eq!(
        "--dangerously-skip-permissions".parse::<ModelId>(),
        Err(ModelIdError::LeadingDash)
    );
    assert_eq!(
        "opus sonnet".parse::<ModelId>(),
        Err(ModelIdError::InvalidCharacter(' '))
    );
    assert_eq!(
        "a".repeat(MAX_MODEL_ID_LEN + 1).parse::<ModelId>(),
        Err(ModelIdError::TooLong)
    );
    assert!(serde_json::from_str::<ModelId>("\"x\ny\"").is_err());
    assert_eq!(
        serde_json::to_string(&ModelId::default_agent_model()).unwrap(),
        format!("\"{DEFAULT_AGENT_MODEL}\"")
    );
    assert_eq!(
        "opus".parse::<ModelId>().unwrap().provider(),
        AgentProvider::Claude
    );
}

#[test]
fn permission_mode_wire_strings_round_trip() {
    for (mode, wire) in [
        (PermissionMode::Default, "default"),
        (PermissionMode::AcceptEdits, "acceptEdits"),
        (PermissionMode::Plan, "plan"),
        (PermissionMode::BypassPermissions, "bypassPermissions"),
    ] {
        assert_eq!(mode.as_str(), wire);
        assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{wire}\""));
        assert_eq!(
            serde_json::from_str::<PermissionMode>(&format!("\"{wire}\"")).unwrap(),
            mode
        );
        assert_eq!(wire.parse::<PermissionMode>(), Ok(mode));
        assert_eq!(PermissionMode::parse_lossy(wire), mode);
    }
    assert!(serde_json::from_str::<PermissionMode>("\"typo\"").is_err());
    assert!("bypass".parse::<PermissionMode>().is_err());
    assert_eq!(PermissionMode::parse_lossy("typo"), PermissionMode::Default);
    assert_eq!(PermissionMode::default(), PermissionMode::Default);
}

#[test]
fn provider_and_role_wire_strings() {
    assert_eq!(
        serde_json::to_string(&AgentProvider::Codex).unwrap(),
        "\"codex\""
    );
    assert_eq!("claude".parse::<AgentProvider>(), Ok(AgentProvider::Claude));
    for provider in AgentProvider::ALL {
        let encoded = serde_json::to_string(&provider).unwrap();
        assert_eq!(
            serde_json::from_str::<AgentProvider>(&encoded).unwrap(),
            provider
        );
        assert_eq!(provider.as_str().parse::<AgentProvider>(), Ok(provider));
    }
    assert!("gateway".parse::<AgentProvider>().is_err());
    for role in [Role::User, Role::Assistant, Role::Tool] {
        let wire = serde_json::to_string(&role).unwrap();
        assert_eq!(wire, format!("\"{}\"", role.as_str()));
        assert_eq!(serde_json::from_str::<Role>(&wire).unwrap(), role);
    }
    assert_eq!(Role::parse_lossy("system"), Role::Assistant);
    assert_eq!(Role::parse_lossy("user"), Role::User);
}

#[test]
fn catalog_matches_both_pickers() {
    // Web `state::available_models` and desktop `DESKTOP_MODELS`.
    let rows: Vec<(&str, &str, &str)> = MODEL_CATALOG
        .iter()
        .map(|m| (m.id, m.label, m.provider.as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("cursor/default", "Cursor default", "cursor"),
            ("antigravity/default", "Antigravity default", "antigravity"),
            ("grok/default", "Grok default", "grok"),
            ("opencode/default", "OpenCode default", "opencode"),
        ]
    );
    assert!(model_info(DEFAULT_AGENT_MODEL).is_some());
    let mut ids: Vec<&str> = MODEL_CATALOG.iter().map(|m| m.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), MODEL_CATALOG.len());
}

#[test]
fn model_labels_cover_recorded_claude_ids() {
    assert_eq!(model_label("claude-sonnet-4-6"), "Claude Sonnet 4.6");
    assert_eq!(model_label("claude-haiku-4-5-20251001"), "Claude Haiku 4.5");
    assert_eq!(model_label("claude-sonnet-4-20250514"), "Claude Sonnet 4");
    assert_eq!(model_label("claude-opus-4-8@20260101"), "Claude Opus 4.8");
    assert_eq!(
        model_label("us.anthropic.claude-opus-4-8-v1:0"),
        "Claude Opus 4.8"
    );
    assert_eq!(model_label("claude-sonnet-4-6[1m]"), "Claude Sonnet 4.6 1M");
    assert_eq!(model_label("opus[1m]"), "Claude Opus 1M");
    assert_eq!(model_label("sonnet"), "Claude Sonnet");
    assert_eq!(model_label("gpt-5.5"), "GPT-5.5");
    assert_eq!(model_label("gpt-4.1-mini"), "gpt-4.1-mini");
    assert_eq!(model_label("default"), "default");
    assert_eq!(model_label("claude-next"), "claude-next");
}

#[test]
fn provider_routing() {
    // Web/desktop `provider_for_model_id` cases.
    assert_eq!(
        provider_for_model_id("claude-sonnet-4-6"),
        AgentProvider::Claude
    );
    assert_eq!(provider_for_model_id("gpt-5.5"), AgentProvider::Codex);
    // Off-catalog ids keep the prefix rule.
    assert_eq!(
        provider_for_model_id("claude-sonnet-4-20250514"),
        AgentProvider::Claude
    );
    assert_eq!(provider_for_model_id("o3"), AgentProvider::Codex);
    // Bare Claude aliases no longer route to Codex.
    assert_eq!(provider_for_model_id("opus"), AgentProvider::Claude);
    assert_eq!(AgentProvider::for_model("sonnet"), AgentProvider::Claude);
}

/// `ModelId` accepts `opus[1m]`; it used to fall through to Codex.
#[test]
fn claude_ids_with_a_context_suffix_and_other_cli_forms_route_to_claude() {
    for id in [
            "opus[1m]",
            "sonnet[1m]",
            "default",
            "opusplan",
            "claude-sonnet-4-6[1m]",
            "claude-sonnet-4-5-20250929[1m]",
            "us.anthropic.claude-sonnet-4-20250514-v1:0",
            "anthropic.claude-3-5-haiku-20241022-v1:0",
            "arn:aws:bedrock:us-east-1:123456789012:application-inference-profile/us.anthropic.claude-opus-4-1-20250805-v1:0",
        ] {
            assert!(id.parse::<ModelId>().is_ok(), "{id}");
            assert_eq!(provider_for_model_id(id), AgentProvider::Claude, "{id}");
        }
    // A Vertex id routes to Claude, though `ModelId` does not accept `@`.
    assert_eq!(
        provider_for_model_id("claude-sonnet-4@20250514"),
        AgentProvider::Claude
    );
    for id in [
        "gpt-5.5",
        "gpt-5.5[1m]",
        "o3",
        "[1m]",
        "codex-opus",
        "opus-x",
    ] {
        assert_eq!(provider_for_model_id(id), AgentProvider::Codex, "{id}");
    }
    assert_eq!(strip_context_suffix("opus[1m]"), "opus");
    assert_eq!(strip_context_suffix("opus"), "opus");
    assert_eq!(strip_context_suffix("[1m]"), "[1m]");
    assert_eq!(strip_context_suffix("opus1m]"), "opus1m]");
}

#[test]
fn default_model_covers_every_builtin_provider() {
    for provider in AgentProvider::ALL {
        let model = provider.default_model();
        if provider == AgentProvider::Acp {
            assert_eq!(model, None);
        } else {
            let id = model.expect("built-in provider has a default model");
            assert_eq!(AgentProvider::for_model(id), provider);
        }
    }
    assert_eq!(
        AgentProvider::Claude.default_model(),
        Some(DEFAULT_AGENT_MODEL)
    );
}
