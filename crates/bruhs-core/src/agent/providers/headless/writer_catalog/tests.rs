use super::*;
use bruhs_models::delivery::generation::GenerationOptions;
use serde_json::json;

#[tokio::test]
async fn writer_catalog_for_provider_limits_metadata_to_the_requested_runtime() {
    let _listings = test_listings::install(vec![
        (
            AgentProvider::Codex,
            json!({"models":[{"slug":"local","display_name":"Local"}]}),
        ),
        (
            AgentProvider::Claude,
            json!({"models":[{"value":"claude-one","displayName":"One"}]}),
        ),
    ]);
    let catalog = writer_catalog_for_provider(std::path::Path::new(""), AgentProvider::Codex)
        .await
        .unwrap();
    assert_eq!(catalog.models.len(), 1);
    assert_eq!(catalog.models[0].id, "codex/local");
}

#[test]
fn catalog_distinguishes_current_models_from_older_selectable_models() {
    let claude = parse(
        AgentProvider::Claude,
        &json!({"models":[
            {"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5"},
            {"value":"fable[1m]","resolvedModel":"claude-fable-5-2","displayName":"Fable 5.2"},
            {"value":"claude-opus-4-8","displayName":"Opus 4.8"},
            {"value":"claude-fable-5-1","displayName":"Fable 5.1"},
            {"value":"claude-sonnet-4-6","displayName":"Sonnet 4.6"}
        ]}),
    )
    .unwrap();
    assert_eq!(
        claude
            .iter()
            .map(|model| (model.label.as_str(), model.is_legacy))
            .collect::<Vec<_>>(),
        [
            ("Claude Opus 5.5", false),
            ("Claude Fable 5.2", false),
            ("Claude Opus 4.8", true),
            ("Claude Fable 5.1", true),
            ("Claude Sonnet 4.6", false),
        ]
    );
    let codex = parse(
        AgentProvider::Codex,
        &json!({"models":[
            {"slug":"gpt-6.2-sol"},
            {"slug":"gpt-6.1-sol"},
            {"slug":"gpt-6-astra"},
            {"slug":"gpt-6-sol"},
            {"slug":"gpt-5.5"},
            {"slug":"custom","isLegacy":true}
        ]}),
    )
    .unwrap();
    assert_eq!(
        codex
            .iter()
            .map(|model| model.is_legacy)
            .collect::<Vec<_>>(),
        [false, false, false, true, true, true]
    );
    let old_host = parse(
        AgentProvider::Codex,
        &json!({"models":[{"slug":"gpt-5.5"}]}),
    )
    .unwrap();
    assert!(!old_host[0].is_legacy);
}

#[test]
fn codex_exposes_visible_models_and_resolves_their_reported_capabilities() {
    let list = parse(
        AgentProvider::Codex,
        &json!({"models":[
            {"slug":"ignored","visibility":"hide"},
            {"slug":"--invalid"},
            {"slug":"new-codex","display_name":"New Codex","visibility":"list",
             "supported_reasoning_levels":[{"effort":"medium"},{"effort":"high"}],
             "default_reasoning_level":"high","service_tiers":[
                 {"id":"ultrafast","name":"Ultra Fast","description":"Uses more quota"}],
             "available_access_programs":{"cyber":["standard"]}},
            {"slug":"ordinary","visibility":"list"}
        ]}),
    )
    .unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[1].options.is_empty());
    let m = &list[0];
    assert_eq!(m.id, "codex/new-codex");
    let options = serde_json::from_value(json!({"service_tier":"ultrafast"})).unwrap();
    let resolved = m.resolve(&options).unwrap();
    assert_eq!(resolved.configured(OptionKind::Effort), Some("high"));
    assert_eq!(
        resolved.configured(OptionKind::CyberAccessProgram),
        Some("standard")
    );
    assert_eq!(
        resolved.configured(OptionKind::ServiceTier),
        Some("ultrafast")
    );
    assert_eq!(
        m.options[1].choices[1].description.as_deref(),
        Some("Uses more quota")
    );
    assert!(m
        .resolve(&serde_json::from_value(json!({"effort":"unlisted"})).unwrap())
        .is_none());
}

#[test]
fn claude_resolves_aliases_and_only_offers_reported_switches() {
    let list = parse(
        AgentProvider::Claude,
        &json!({"models":[
            {"value":"default"},
            {"value":"opus[1m]","resolvedModel":"claude-new","displayName":"New Claude",
             "supportsEffort":true,"supportedEffortLevels":["low","max"],
             "supportsFastMode":true,"supportsThinkingOff":false}
        ]}),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    let m = &list[0];
    assert_eq!(m.id, "claude/claude-new[1m]");
    let defaults = m.resolve(&GenerationOptions::default()).unwrap();
    assert_eq!(defaults.configured(OptionKind::Effort), Some("default"));
    assert_eq!(defaults.configured(OptionKind::FastMode), Some("off"));
    assert_eq!(defaults.configured(OptionKind::Thinking), None);
}
