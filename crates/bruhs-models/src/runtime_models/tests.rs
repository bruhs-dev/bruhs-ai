use super::*;

fn cursor(id: &str, label: &str) -> ModelChoice {
    ModelChoice {
        id: format!("cursor/{id}"),
        label: label.to_string(),
        provider: AgentProvider::Cursor,
    }
}

#[test]
fn model_search_ranks_exact_matches_before_favorite_prefixes() {
    let choices = [
        cursor("regular", "Model A"),
        cursor("favorite", "Model B"),
        cursor("exact", "Model"),
    ];
    let favorites = [favorite_key("cursor/favorite")].into();
    let ranked = rank_model_matches(&choices, "  MODEL  ", &favorites);
    assert_eq!(
        ranked,
        [choices[2].clone(), choices[1].clone(), choices[0].clone()]
    );
    assert_eq!(
        rank_model_matches(&choices, "cursor B", &favorites),
        [choices[1].clone()]
    );
    assert_eq!(favorite_key("codex/gpt-5.5"), favorite_key("gpt-5.5"));
}

#[test]
fn built_in_picker_defaults_fill_only_empty_catalogs() {
    let codex = ModelChoice {
        id: "codex/fixture".into(),
        label: "Fixture".into(),
        provider: AgentProvider::Codex,
    };
    let mut models = vec![codex.clone()];
    add_builtin_picker_defaults(&mut models);
    add_builtin_picker_defaults(&mut models);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0], codex);
    assert_eq!(
        Some(models[1].id.as_str()),
        AgentProvider::Claude.default_model()
    );
}

#[test]
fn parses_the_cli_listing_with_colour_and_markers() {
    let output = "\u{1b}[2mAvailable models\u{1b}[22m\n\n\
            \u{1b}[32mauto\u{1b}[39m \u{1b}[2m- Auto\u{1b}[22m\u{1b}[2m (current, default)\u{1b}[22m\n\
            \u{1b}[36mgpt-5\u{1b}[39m \u{1b}[2m- GPT-5\u{1b}[22m\n\
            claude-opus-4-8 - Claude 4.8 Opus (Thinking)\n\
            composer-2\n\n\
            \u{1b}[2mTip: use \u{1b}[36m--model <id>\u{1b}[39m to switch.\u{1b}[22m\n";
    assert_eq!(
        parse_cursor_models(output),
        Some(vec![
            cursor("auto", "Auto"),
            cursor("gpt-5", "GPT-5"),
            cursor("claude-opus-4-8", "Claude 4.8 Opus (Thinking)"),
            cursor("composer-2", "composer-2"),
        ])
    );
}

#[test]
fn reads_only_listing_lines_between_the_header_and_footer() {
    let output = "Loading models…\nAvailable models:\n\n\
            auto (current)\n\
            Fetching more\n\
            \u{1b}]8;;https://cursor.com\u{7}gpt-5\u{1b}]8;;\u{1b}\\ - GPT-5\n\n\
            Tip: use --model <id>\n\
            after - Not a model\n";
    assert_eq!(
        parse_cursor_models(output),
        Some(vec![cursor("auto", "auto"), cursor("gpt-5", "GPT-5")])
    );
    assert_eq!(parse_cursor_models("Loading models…\nauto - Auto\n"), None);
    assert_eq!(parse_cursor_models(""), None);
}

#[test]
fn skips_invalid_ids_repeats_and_the_empty_listing() {
    assert_eq!(
        parse_cursor_models("No models available for this account."),
        Some(Vec::new())
    );
    let output = "Available models\n-flag - Not a model\ngpt-5 - GPT-5\ngpt-5 - GPT-5 again\n";
    assert_eq!(
        parse_cursor_models(output),
        Some(vec![cursor("gpt-5", "GPT-5")])
    );
}

#[test]
fn discovered_models_follow_their_runtimes_catalog_entry() {
    let models = picker_models(&[
        cursor("gpt-5", "GPT-5"),
        cursor("default", "Duplicate of the catalog"),
        cursor("gpt-5", "Repeat"),
        cursor("auto", "Auto"),
        ModelChoice {
            id: "opencode/x".into(),
            label: "Filed under the wrong runtime".into(),
            provider: AgentProvider::Cursor,
        },
    ]);
    assert_eq!(models.len(), MODEL_CATALOG.len() + 2);
    let default = models
        .iter()
        .position(|model| model.id == "cursor/default")
        .unwrap();
    assert_eq!(models[default + 1], cursor("gpt-5", "GPT-5"));
    assert_eq!(models[default + 2], cursor("auto", "Auto"));
    assert_eq!(models[default + 3].provider, AgentProvider::Antigravity);
    assert_eq!(picker_models(&[]).len(), MODEL_CATALOG.len());
}

#[test]
fn native_choices_only_appear_when_reported() {
    let codex = ModelChoice {
        id: "codex/new-model".into(),
        label: "New Codex model".into(),
        provider: AgentProvider::Codex,
    };
    let models = listed_models(&[
        (AgentProvider::Claude, RuntimeModels::default()),
        (
            AgentProvider::Codex,
            RuntimeModels {
                models: vec![codex.clone()],
                error: None,
            },
        ),
    ]);
    assert_eq!(models.first(), Some(&codex));
    assert_eq!(
        models
            .iter()
            .filter(|m| m.provider == AgentProvider::Codex)
            .count(),
        1
    );
    assert!(models
        .iter()
        .filter(|model| model.provider == AgentProvider::Claude)
        .map(|model| model.id.as_str())
        .eq(MODEL_CATALOG
            .iter()
            .filter(|model| model.provider == AgentProvider::Claude)
            .map(|model| model.id)));
}

#[test]
fn listings_replace_per_runtime_and_explain_failures() {
    let mut listings = Vec::new();
    let listed = RuntimeModels {
        models: vec![cursor("gpt-5", "GPT-5")],
        error: None,
    };
    assert!(replace_listing(
        &mut listings,
        AgentProvider::Cursor,
        listed.clone()
    ));
    assert!(!replace_listing(
        &mut listings,
        AgentProvider::Cursor,
        listed
    ));
    assert_eq!(listed_models(&listings).len(), MODEL_CATALOG.len() + 1);
    assert_eq!(listing_error_line(&listings, AgentProvider::Cursor), None);
    let failed = RuntimeModels {
        models: Vec::new(),
        error: Some("Run `cursor-agent update`.".into()),
    };
    assert!(replace_listing(
        &mut listings,
        AgentProvider::Cursor,
        failed
    ));
    assert_eq!(listings.len(), 1);
    assert_eq!(
        listing_error_line(&listings, AgentProvider::Cursor).as_deref(),
        Some("Cursor models unavailable: Run `cursor-agent update`.")
    );
    assert_eq!(listing_error_line(&listings, AgentProvider::Claude), None);
    let stale = RuntimeModels {
        models: vec![cursor("gpt-5", "GPT-5")],
        error: Some("timed out".into()),
    };
    replace_listing(&mut listings, AgentProvider::Cursor, stale);
    assert_eq!(
        listing_error_line(&listings, AgentProvider::Cursor).as_deref(),
        Some("Cursor models may be out of date: timed out")
    );
}

#[test]
fn arriving_rows_keep_the_highlight_on_its_model() {
    let before = picker_models(&[]);
    let after = picker_models(&[cursor("gpt-5", "GPT-5"), cursor("auto", "Auto")]);
    // A catalog row after the Cursor group keeps its model, not its index.
    let grok = before.iter().position(|m| m.id == "grok/default").unwrap();
    let previous = highlighted_id(&before, None, grok);
    let moved = reanchor_highlight(previous, &after, None, grok);
    assert_eq!(after[moved].id, "grok/default");
    assert_eq!(moved, grok + 2);
    // The custom row's model becoming a listed row keeps the highlight.
    let previous = highlighted_id(&before, Some("cursor/gpt-5"), before.len());
    assert_eq!(previous, Some("cursor/gpt-5"));
    let moved = reanchor_highlight(previous, &after, None, before.len());
    assert_eq!(after[moved].id, "cursor/gpt-5");
    // A model that disappears clamps the highlight into the rows.
    let short = vec![cursor("gpt-5", "GPT-5")];
    assert_eq!(reanchor_highlight(Some("gone"), &short, None, 9), 0);
    assert_eq!(reanchor_highlight(None, &[], None, 3), 0);
    assert_eq!(highlighted_id(&short, None, 4), None);
}

#[test]
fn list_errors_are_short_and_name_the_fix() {
    assert_eq!(
        cursor_list_error("error: unknown option '--list-models'\n"),
        "This Cursor CLI cannot list models. Run `cursor-agent update`."
    );
    assert_eq!(
            cursor_list_error(
                "Error: Authentication required. Run 'agent login', pass --api-key/--auth-token, or set CURSOR_API_KEY/CURSOR_AUTH_TOKEN.\n"
            ),
            "Authentication required. Run 'agent login', pass --api-key/--auth-token, or set CURSOR_API_KEY/CURSOR_AUTH_TOKEN."
        );
    assert_eq!(cursor_list_error(""), "Cursor could not list models.");
    assert!(cursor_list_error(&"x".repeat(500)).ends_with('…'));
}

#[test]
fn wire_form_omits_a_missing_error() {
    let json = serde_json::to_string(&RuntimeModels {
        models: vec![cursor("gpt-5", "GPT-5")],
        error: None,
    })
    .unwrap();
    assert_eq!(
        json,
        r#"{"models":[{"id":"cursor/gpt-5","label":"GPT-5","provider":"cursor"}]}"#
    );
    assert_eq!(
        serde_json::from_str::<RuntimeModels>("{}").unwrap(),
        RuntimeModels::default()
    );
}

#[test]
fn parses_antigravity_acp_and_api_model_listings() {
    let session = serde_json::json!({
        "configOptions": [
            {"id": "mode", "options": [{"value": "plan", "name": "Plan"}]},
            {
                "id": "model",
                "type": "select",
                "options": [
                    {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
                    {"group": "Gemini", "options": [
                        {"value": "gemini-4-argon", "name": "Gemini 4 Argon"},
                        {"value": "gemini-4-neon", "name": "Duplicate"}
                    ]}
                ]
            }
        ],
        "models": {
            "availableModels": [
                {"modelId": "gemini-3.8-flash", "name": "Gemini 3.8 Flash"},
                {"modelId": "default", "name": "Default"}
            ]
        }
    });
    let parsed = parse_acp_models(&session, AgentProvider::Antigravity);
    assert_eq!(
        parsed
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("antigravity/gemini-4-neon", "Gemini 4 Neon"),
            ("antigravity/gemini-4-argon", "Gemini 4 Argon"),
            ("antigravity/gemini-3.8-flash", "Gemini 3.8 Flash"),
        ]
    );

    let api = serde_json::json!({
        "models": {
            "claude-sonnet-5": {"displayName": "Claude Sonnet 5", "modelProvider": "MODEL_PROVIDER_ANTHROPIC"},
            "gemini-4-neon": {"displayName": "Gemini 4 Neon", "modelProvider": "MODEL_PROVIDER_GOOGLE"},
            "gemini-4-argon": {"modelProvider": "MODEL_PROVIDER_GOOGLE"},
            "hidden-model": {"displayName": "Hidden", "hidden": true}
        }
    });
    let from_api = parse_antigravity_models(&api);
    assert_eq!(
        from_api
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("antigravity/gemini-4-argon", "gemini-4-argon"),
            ("antigravity/gemini-4-neon", "Gemini 4 Neon"),
            ("antigravity/claude-sonnet-5", "Claude Sonnet 5"),
        ]
    );
}
