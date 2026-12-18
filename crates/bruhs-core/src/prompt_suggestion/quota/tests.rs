use super::*;

#[test]
fn claude_warnings_block_until_reset_without_treating_tokens_as_quota() {
    let mut limits = ClaudeLimits(BTreeMap::new());
    limits.observe(&json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":200}}), 100);
    assert!(!limits.permits(199));
    assert!(limits.permits(200));
}

#[test]
fn a_healthy_claude_window_does_not_clear_a_different_warning() {
    let mut limits = ClaudeLimits(BTreeMap::new());
    limits.observe(&json!({"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"seven_day"}}), 100);
    limits.observe(&json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour"}}), 100);
    assert!(!limits.permits(100));
    limits.observe(&json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day"}}), 100);
    assert!(limits.permits(100));
}

#[test]
fn codex_reserves_twenty_percent_in_every_active_window() {
    let mut result =
        json!({"rateLimits":{"primary":{"usedPercent":79,"resetsAt":200},"secondary":null}});
    assert!(codex_permits(&result, 100));
    result["rateLimits"]["primary"]["usedPercent"] = json!(80);
    assert!(!codex_permits(&result, 100));
    result["rateLimits"]["primary"]["usedPercent"] = json!(10);
    result["rateLimits"]["secondary"] = json!({"usedPercent":95,"resetsAt":500});
    assert!(!codex_permits(&result, 100));
}

#[test]
fn codex_skips_unknown_expired_and_rejected_snapshots() {
    for result in [
        json!({}),
        json!({"rateLimits":{"primary":{"usedPercent":20,"resetsAt":99}}}),
        json!({"rateLimits":{"rateLimitReachedType":"usage_limit","primary":{"usedPercent":20,"resetsAt":200}}}),
    ] {
        assert!(!codex_permits(&result, 100));
    }
}
