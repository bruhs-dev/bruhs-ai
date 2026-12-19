use super::*;

#[test]
fn model_maker_is_distinct_from_the_runtime() {
    assert_eq!(
        third_party_model_maker("cursor/claude-sonnet-high", ""),
        Some(ModelMaker::Anthropic)
    );
    assert_eq!(
        third_party_model_maker("antigravity/another-id", "GPT-5 High"),
        Some(ModelMaker::OpenAi)
    );
    assert_eq!(
        third_party_model_maker("cursor/gemini-pro", ""),
        Some(ModelMaker::Google)
    );
    for id in [
        "cursor/auto",
        "cursor/composer-2",
        "antigravity/gemini-pro",
        "codex/gpt-5",
    ] {
        assert_eq!(third_party_model_maker(id, ""), None, "{id}");
    }
}

#[test]
fn cursor_groups_only_distinct_efforts_for_the_exact_same_model() {
    let models = [
        ("cursor/gpt-5-low", "GPT-5 Low", AgentProvider::Cursor),
        ("cursor/gpt-5.1-low", "GPT-5.1 Low", AgentProvider::Cursor),
        ("cursor/gpt-5-high", "GPT-5 High", AgentProvider::Cursor),
        (
            "cursor/gpt-5-fast-high",
            "GPT-5 Fast High",
            AgentProvider::Cursor,
        ),
        (
            "cursor/gpt-5-medium",
            "GPT-5 Cursor Variant Medium",
            AgentProvider::Cursor,
        ),
        ("cursor/gpt-5-max", "GPT-5 Max", AgentProvider::Cursor),
        (
            "antigravity/gpt-5-high",
            "GPT-5 High",
            AgentProvider::Antigravity,
        ),
    ]
    .map(|(id, label, provider)| ModelChoice {
        id: id.into(),
        label: label.into(),
        provider,
    });
    assert_eq!(
        cursor_effort_groups(&models),
        vec![vec![0, 2], vec![1], vec![3], vec![4], vec![5], vec![6]],
    );
}

#[test]
fn variants_show_advertised_effort_alongside_the_original_selection() {
    assert_eq!(
        model_variant_label("cursor/gpt-5-high", "GPT-5"),
        ("GPT-5", Some("High"))
    );
    assert_eq!(
        model_variant_label("antigravity/claude-xhigh", "Claude (Extra High)"),
        ("Claude", Some("Extra high"))
    );
    assert_eq!(
        model_variant_label("cursor/claude-non-thinking", "Claude non-thinking"),
        ("Claude non-thinking", None)
    );
    assert_eq!(
        model_variant_label("cursor/composer-2", "Composer 2"),
        ("Composer 2", None)
    );
}
