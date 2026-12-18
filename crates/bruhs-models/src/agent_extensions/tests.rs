use super::*;

#[test]
fn quota_reset_countdowns_match_the_window() {
    let now = 1_000;
    let reset = now + 3 * 3600 + 15 * 60;
    assert_eq!(quota_countdown(now, now), "now");
    assert_eq!(quota_countdown(reset, now), "in 3h 15m");
    assert_eq!(quota_countdown(now + 2 * 86400 + 5 * 3600, now), "in 2d 5h");
}

#[test]
fn unknown_prices_remain_unknown_and_cache_is_not_counted_as_input() {
    let record = UsageRecord {
        id: "turn".into(),
        thread_id: "thread".into(),
        session_id: None,
        model: "local".into(),
        project: "p".into(),
        at: 0,
        input: 100,
        output: 20,
        cache_read: 500,
        cache_write: 30,
        requested_speed: Default::default(),
        cli_cost_usd: None,
    };
    let mut total = UsageTotal::default();
    total.add(&record, None);
    assert_eq!(total.input, 100);
    assert_eq!(total.cache_read, 500);
    assert_eq!(total.estimated_usd, None);
    let mut priced = UsageTotal::default();
    priced.add(
        &record,
        Some(&ModelPrice {
            input_per_million: 2.0,
            output_per_million: 10.0,
            cache_read_per_million: 0.2,
            cache_write_per_million: 2.0,
            fast: None,
        }),
    );
    assert!((priced.estimated_usd.unwrap() - 0.00056).abs() < 1e-12);
}
#[test]
fn environment_rows_keep_entry_order_across_serialization() {
    let raw = r##"{"id":"work","name":"Work","command":"agent","environment":{"Z":{"kind":"plain","value":"last alphabetically"},"A":{"kind":"plain","value":""}}}"##;
    let agent: AcpInstance = serde_json::from_str(raw).unwrap();
    let restored: AcpInstance =
        serde_json::from_slice(&serde_json::to_vec(&agent).unwrap()).unwrap();
    assert_eq!(
        restored
            .environment
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["Z", "A"]
    );
}

#[test]
fn optional_acp_accent_round_trips_with_legacy_config() {
    let mut agent: AcpInstance = serde_json::from_value(serde_json::json!({
        "id":"local", "name":"Local", "command":"agent"
    }))
    .unwrap();
    assert!(agent.validate().is_ok());
    assert!(serde_json::to_value(&agent)
        .unwrap()
        .get("accent_color")
        .is_none());
    agent.accent_color = Some("#17B89a".into());
    assert!(agent.validate().is_ok());
    assert_eq!(
        parse_accent_color(agent.accent_color.as_ref().unwrap()),
        Some(0x17b89a)
    );
    assert_eq!(
        serde_json::from_value::<AcpInstance>(serde_json::to_value(&agent).unwrap()).unwrap(),
        agent
    );
    for invalid in ["", "#123", "#aabbccdd", "abcdef", "#+12345", "#az1234"] {
        agent.accent_color = Some(invalid.into());
        assert!(agent.validate().is_err());
    }
}

#[test]
fn rejects_duplicate_agents_and_invalid_prices() {
    let agent = AcpInstance {
        driver: None,
        id: "a".into(),
        name: "Agent".into(),
        registry: None,
        accent_color: None,
        command: "agent".into(),
        args: vec![],
        environment: Default::default(),
        models: vec!["default".into()],
        modes: BTreeMap::new(),
        mode_config_id: None,
        model_config_id: None,
        enabled: false,
    };
    assert!(agent.validate().is_ok());
    assert!(ExtensionConfig {
        acp: vec![agent.clone(), agent],
        ..Default::default()
    }
    .validate()
    .is_err());
    assert!(ExtensionConfig {
        acp: vec![],
        prices: BTreeMap::from([(
            "m".into(),
            ModelPrice {
                input_per_million: -1.0,
                ..ModelPrice::default()
            }
        )]),
        ..Default::default()
    }
    .validate()
    .is_err());
}
