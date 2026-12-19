use super::*;
#[test]
fn uses_account_allowances_not_other_codex_pools() {
    let rows = account_windows(
        &json!({"rateLimits":{"limitId":"other","primary":{"usedPercent":99}},
         "rateLimitsByLimitId":{"codex":{"planType":"free","primary":{"usedPercent":39}, "secondary":{"usedPercent":42,"windowDurationMins":500},"individualLimit":{"remainingPercent":80}}},
        }),
        10,
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].duration_minutes, Some(43200));
    assert_eq!(rows[1].duration_minutes, Some(500));
    assert_eq!(rows[2].used_percent, 20.0);
}
#[test]
fn monthly_zero_cap_requires_an_explicit_enabled_allowance() {
    for (extra, expected) in [
        (json!({"is_enabled":true,"monthly_limit":0.0}), true),
        (json!({"is_enabled":false,"monthly_limit":0}), false),
        (json!({"is_enabled":true,"monthly_limit":400}), false),
        (json!({"is_enabled":true}), false),
    ] {
        assert_eq!(
            claude_zero_spend_cap(&json!({"extra_usage":extra})),
            expected
        );
    }
}

#[test]
fn claude_scopes_and_spend_use_reported_units() {
    let report = json!({"rate_limits_available":true, "rate_limits":{
        "five_hour":{"utilization":25,"resets_at":"2026-10-01T12:00:00Z"},
        "seven_day":null,"model_scoped":[{"display_name":"Opus","utilization":33}],
        "extra_usage":{"is_enabled":true,"monthly_limit":200,"used_credits":150},
        "spend":{"enabled":true,"used":{"amount_minor":20,"currency":"USD","exponent":2},"limit":{"amount_minor":50,"currency":"USD","exponent":2}}
    }});
    let windows = claude_windows(&report, 1).unwrap();
    assert_eq!(windows.len(), 3);
    assert!(windows[0].resets_at.is_some());
    assert_eq!(windows[1].name, "seven_day_Opus");
    assert_eq!(windows[2].used_percent, 40.);
    let mut mismatch = report;
    mismatch["rate_limits"]["spend"]["limit"]["currency"] = json!("GBP");
    assert_eq!(claude_windows(&mismatch, 1).unwrap()[2].used_percent, 75.);
    assert!(claude_windows(&json!({"rate_limits_available":false}), 1).is_none());
}
#[test]
fn claude_keeps_latest_complete_observation_from_older_journal() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let entry = |pct, time| {
        json!({"kind":"limit","value":{"provider":"claude","account":"current","name":"five_hour","used_percent":pct,"observed_at":time,"resets_at":null}}).to_string()
    };
    std::fs::write(
        root.path().join("usage.jsonl"),
        [entry(25, 20), entry(60, 15), "{".into()].join("\n"),
    )
    .unwrap();
    let rows = claude_windows_at(root.path()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].used_percent, 25.);
}
