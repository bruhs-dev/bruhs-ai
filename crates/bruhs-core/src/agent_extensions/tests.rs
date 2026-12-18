use super::*;

fn edit_usage_model_pricing_at(
    root: &Path,
    model: &str,
    expected: &UsageModelPricing,
    edit: UsageModelPricing,
) -> std::io::Result<()> {
    edit_usage_model_prices_at(
        root,
        vec![UsageModelPricingChange {
            model: model.into(),
            expected: expected.clone(),
            edit,
        }],
    )
}

#[test]
fn usage_price_batch_checks_every_row_and_validates_final_mappings() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path();
    let change = |model: &str, expected: Option<&str>, alias: Option<&str>| {
        let mapped = |target: Option<&str>| UsageModelPricing {
            price: None,
            alias: target.map(str::to_owned),
        };
        UsageModelPricingChange {
            model: model.into(),
            expected: mapped(expected),
            edit: mapped(alias),
        }
    };
    let a = "codex/a";
    let b = "codex/b";
    assert!(edit_usage_model_prices_at(
        path,
        vec![
            change(a, None, Some(b)),
            change(b, Some(a), Some("codex/c"))
        ],
    )
    .is_err());
    assert!(usage_model_pricing_at(path).unwrap().is_empty());
    assert!(edit_usage_model_prices_at(
        path,
        vec![change(a, None, Some(b)), change(b, None, Some(a))],
    )
    .is_err());
    assert!(usage_model_pricing_at(path).unwrap().is_empty());
    edit_usage_model_prices_at(path, vec![change(a, None, Some(b))]).unwrap();
    let reverse = vec![change(b, None, Some(a)), change(a, Some(b), None)];
    edit_usage_model_prices_at(path, reverse.clone()).unwrap();
    edit_usage_model_prices_at(path, reverse).unwrap();
    let saved = usage_model_pricing_at(path).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[b].alias.as_deref(), Some(a));
}

#[test]
fn usage_price_edits_apply_to_history_without_overwriting_other_model_settings() {
    use bruhs_models::agent_extensions::ModelPrice;

    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path();
    std::fs::write(
        path.join(CONFIG_FILE),
        r#"{"usage_model_filter":{"exclude":[
            {"provider":"codex","model":"codex/skip"}
        ]}}"#,
    )
    .unwrap();
    let price = UsageModelPricing {
        price: Some(ModelPrice {
            input_per_million: 3.0,
            ..Default::default()
        }),
        alias: None,
    };
    let map = UsageModelPricing {
        price: None,
        alias: Some("codex/default".into()),
    };
    let empty = UsageModelPricing::default();
    edit_usage_model_pricing_at(path, "codex/default", &empty, price.clone()).unwrap();
    edit_usage_model_pricing_at(path, "codex/preview", &empty, map.clone()).unwrap();
    edit_usage_model_pricing_at(path, "codex/skip", &empty, map.clone()).unwrap();
    edit_usage_model_pricing_at(path, "codex/preview", &empty, map).unwrap();
    assert!(edit_usage_model_pricing_at(path, "codex/preview", &empty, price).is_err());

    let loop_back = UsageModelPricing {
        price: None,
        alias: Some("codex/preview".into()),
    };
    let original = usage_model_pricing_at(path).unwrap();
    assert!(edit_usage_model_pricing_at(
        path,
        "codex/default",
        &original["codex/default"],
        loop_back
    )
    .is_err());
    assert_eq!(usage_model_pricing_at(path).unwrap(), original);

    let today = bruhs_time::Timestamp::now();
    for (id, model) in [
        ("a", "codex/preview"),
        ("b", "codex/skip"),
        ("c", "codex/default"),
    ] {
        record_at(
            path,
            UsageRecord {
                id: id.into(),
                thread_id: id.into(),
                session_id: Some(id.into()),
                model: model.into(),
                project: "fixture".into(),
                at: today.as_secs(),
                input: 1_000_000,
                output: 0,
                cache_read: 0,
                cache_write: 0,
                requested_speed: Default::default(),
                cli_cost_usd: Some(1.0),
            },
        )
        .unwrap();
    }
    let range = UsageHistoryRange::Daily(today.date());
    let snapshot = shared_history_at(path, range, Some(AgentProvider::Codex)).unwrap();
    assert_eq!(snapshot.by_model.len(), 1);
    assert_eq!(snapshot.by_model["codex/default"].turns, 2);
    assert_eq!(
        snapshot.by_model["codex/default"]
            .estimated_usd
            .map(|price| price.to_string()),
        Some("6".into())
    );
    assert_eq!(snapshot.breakdown.cli_costs["codex"].runs, 2);

    edit_usage_model_pricing_at(path, "codex/default", &original["codex/default"], empty).unwrap();
    let after = shared_history_at(path, range, None).unwrap();
    assert_eq!(after.by_model["codex/default"].unpriced_turns, 2);
}
#[test]
fn journal_deduplicates_a_reconnected_completion_and_retains_unknown_price() {
    let root = bruhs_os::temp::tempdir().unwrap();
    for _ in 0..2 {
        record_at(
            root.path(),
            UsageRecord {
                id: "receipt".into(),
                thread_id: "thread".into(),
                session_id: None,
                model: "model".into(),
                project: "project".into(),
                at: 0,
                input: 100,
                output: 20,
                cache_read: 30,
                cache_write: 0,
                requested_speed: Default::default(),
                cli_cost_usd: None,
            },
        )
        .unwrap();
    }
    let snapshot = snapshot_at(root.path()).unwrap();
    assert_eq!(snapshot.by_model["model"].turns, 1);
    assert_eq!(snapshot.by_model["model"].estimated_usd, None);
    assert_eq!(snapshot.by_day["1970-01-01"].input, 100);
}

#[test]
fn period_breakdown_preserves_priced_costs_and_legacy_speed_across_environments() {
    use bruhs_models::agent_extensions::UsageSpeed;

    let root = bruhs_os::temp::tempdir().unwrap();
    let today = bruhs_time::Timestamp::now();
    let since = today.date();
    let day = since.to_string();
    std::fs::write(root.path().join(CONFIG_FILE), r#"{"prices": {
            "gpt-5.5": {"input_per_million": 4, "output_per_million": 8, "cache_read_per_million": 1, "cache_write_per_million": 2},
            "claude-sonnet-4-6": {"input_per_million": 3, "output_per_million": 5}
        }}"#).unwrap();
    let records = [
        ("gpt-5.5", UsageSpeed::Fast, today.as_secs()),
        ("claude-sonnet-4-6", UsageSpeed::Unknown, today.as_secs()),
        ("codex/unknown", UsageSpeed::Unknown, today.as_secs()),
        (
            "gpt-5.5",
            UsageSpeed::Fast,
            (today - bruhs_time::Span::days(1)).as_secs(),
        ),
    ];
    for (id, (model, requested_speed, at)) in records.into_iter().enumerate() {
        record_at(
            root.path(),
            UsageRecord {
                id: id.to_string(),
                thread_id: "private-thread".into(),
                session_id: Some("private-session".into()),
                project: "private-project".into(),
                model: model.into(),
                at,
                input: 1_000_000,
                output: 1_000_000,
                cache_read: 1_000_000,
                cache_write: 1_000_000,
                requested_speed,
                cli_cost_usd: model.starts_with("claude").then_some(9.),
            },
        )
        .unwrap();
    }
    let mut history = shared_history_at(
        root.path(),
        UsageHistoryRange::Daily(since),
        Some(AgentProvider::Claude),
    )
    .unwrap();
    assert_eq!(history.by_day[&day].turns, 1);
    history.merge(
        shared_history_at(
            root.path(),
            UsageHistoryRange::Daily(since),
            Some(AgentProvider::Codex),
        )
        .unwrap(),
    );
    assert_eq!(history.by_day[&day].unpriced_turns, 1);
    assert_eq!(history.by_day[&day].estimated_usd, None);
    assert_eq!(
        history.by_day[&day].priced_subtotal().unwrap().to_string(),
        "23"
    );
    assert_eq!(history.breakdown.by_day_provider[&day]["codex"].turns, 2);
    assert_eq!(history.breakdown.by_day_provider[&day]["claude"].turns, 1);
    assert_eq!(history.breakdown.cost_by_type.total().to_string(), "23");
    assert_eq!(history.breakdown.cli_costs["claude"].runs, 1);
    assert_eq!(history.breakdown.cli_costs["claude"].usd.to_string(), "9");
    assert_eq!(history.breakdown.sessions_by_provider["codex"], 1);
    assert_eq!(history.breakdown.sessions_by_provider["claude"], 1);
    assert_eq!(history.breakdown.cache_savings.priced_tokens, 4_000_000);
    assert_eq!(
        history.breakdown.cache_savings.estimated_usd.to_string(),
        "11"
    );
    assert_eq!(
        history.breakdown.cost_by_speed[&UsageSpeed::Fast].to_string(),
        "15"
    );
    assert_eq!(
        history.breakdown.cost_by_speed[&UsageSpeed::Unknown].to_string(),
        "8"
    );
    assert!(!serde_json::to_string(&history)
        .unwrap()
        .contains("private-"));
}
#[test]
fn fast_rates_keep_the_premium_and_coverage_separate_from_usage_cost() {
    use bruhs_models::agent_extensions::UsageSpeed;

    let root = bruhs_os::temp::tempdir().unwrap();
    let now = bruhs_time::Timestamp::now();
    std::fs::write(root.path().join(CONFIG_FILE), r#"{"prices": {
            "gpt-5.5": {"input_per_million": 1, "output_per_million": 2, "cache_read_per_million": 0.5, "cache_write_per_million": 0.75,
                "fast": {"input_per_million": 2, "output_per_million": 4, "cache_read_per_million": 1, "cache_write_per_million": 1.5}},
            "codex/fallback": {"input_per_million": 1, "output_per_million": 1}
        }}"#).unwrap();
    for (index, (model, requested_speed)) in [
        ("gpt-5.5", UsageSpeed::Standard),
        ("gpt-5.5", UsageSpeed::Fast),
        ("codex/fallback", UsageSpeed::Fast),
        ("codex/unpriced", UsageSpeed::Fast),
    ]
    .into_iter()
    .enumerate()
    {
        record_at(
            root.path(),
            UsageRecord {
                id: index.to_string(),
                thread_id: "session".into(),
                session_id: None,
                model: model.into(),
                project: "test".into(),
                at: now.as_secs(),
                input: 1_000_000,
                output: 1_000_000,
                cache_read: 1_000_000,
                cache_write: 1_000_000,
                requested_speed,
                cli_cost_usd: None,
            },
        )
        .unwrap();
    }
    let history =
        shared_history_at(root.path(), UsageHistoryRange::Daily(now.date()), None).unwrap();
    let breakdown = &history.breakdown;
    assert_eq!(
        history.by_model["gpt-5.5"]
            .estimated_usd
            .unwrap()
            .to_string(),
        "12.75"
    );
    assert_eq!(breakdown.cost_by_type.total().to_string(), "14.75");
    assert_eq!(
        breakdown.cost_by_speed[&UsageSpeed::Fast].to_string(),
        "10.5"
    );
    assert_eq!(breakdown.fast_pricing.tier_priced_turns, 1);
    assert_eq!(breakdown.fast_pricing.standard_fallback_turns, 1);
    assert_eq!(breakdown.fast_pricing.unpriced_turns, 1);
    assert_eq!(breakdown.fast_pricing.premium_usd.to_string(), "4.25");
    assert_eq!(breakdown.cache_savings.estimated_usd.to_string(), "4.25");

    let mut old = SharedUsageHistory::default();
    old.breakdown.cost_by_speed.insert(UsageSpeed::Fast, 3.);
    old.merge(history);
    assert!(old.breakdown.fast_pricing.includes_legacy_report);
    assert_eq!(old.breakdown.fast_pricing.premium_usd.to_string(), "4.25");
}

#[test]
fn rolling_history_filters_exact_boundaries_before_aggregating_hours() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let end = bruhs_time::Timestamp::now().as_secs().div_euclid(3600) * 3600 + 234;
    let start = end - 86_400;
    for (input, at) in [(8, start - 1), (1, start), (2, end - 1), (4, end)] {
        record_at(
            root.path(),
            UsageRecord {
                id: input.to_string(),
                thread_id: "private-thread".into(),
                session_id: None,
                model: "gpt-5.5".into(),
                project: "private-project".into(),
                at,
                input,
                output: 0,
                cache_read: 0,
                cache_write: 0,
                requested_speed: Default::default(),
                cli_cost_usd: None,
            },
        )
        .unwrap();
    }
    let range = UsageHistoryRange::Last24h { end };
    let shared = shared_history_at(root.path(), range, Some(AgentProvider::Codex)).unwrap();
    let local = snapshot_for_period_at(root.path(), range, Some(AgentProvider::Codex)).unwrap();
    assert_eq!(local.by_model["gpt-5.5"].input, 3);
    assert!(shared.by_day.is_empty());
    let first_hour = start.div_euclid(3600) * 3600;
    let last_hour = end.div_euclid(3600) * 3600;
    assert_eq!(shared.by_hour.len(), 2);
    assert_eq!(
        shared.breakdown.by_hour_provider[&first_hour]["codex"].input,
        1
    );
    assert_eq!(
        shared.breakdown.by_hour_provider[&last_hour]["codex"].input,
        2
    );
}

#[test]
fn quota_is_reported_not_inferred_from_missing_metadata() {
    assert!(limits_from_codex(&serde_json::json!({}), 10).is_empty());
    let windows = limits_from_codex(
        &serde_json::json!({"rateLimits":{"primary":{"usedPercent":25.0,"resetsAt":100}}}),
        10,
    );
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].resets_at, Some(100));
}
