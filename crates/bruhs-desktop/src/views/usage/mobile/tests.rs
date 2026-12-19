#[test]
fn mobile_history_uses_desktop_totals_and_hourly_buckets_without_private_notices() {
    use bruhs_models::agent_extensions::{UsageDashboardReport, UsageTotal};
    let mut data = UsageDashboardReport {
        last_24h_ending_at: Some(172_800),
        notices: vec!["private account".into()],
        ..Default::default()
    };
    let usage = UsageTotal {
        turns: 1,
        input: 100,
        output: 25,
        cache_read: 14,
        estimated_usd: Some(0.31),
        ..Default::default()
    };
    data.report.by_model.insert("gpt-5.4".into(), usage.clone());
    data.report.by_hour.insert(86400, usage.clone());
    data.report
        .breakdown
        .by_hour_provider
        .entry(86400)
        .or_default()
        .insert("codex".into(), usage);
    let report = super::super::history::mobile_report(&data, 0, 172800);
    assert_eq!(report.labels.len(), 24);
    assert_eq!(report.series[0].points[0], (139, Some(0.31)));
    assert_eq!(report.total.priced_subtotal(), Some(0.31));
    assert!(report.partial);
    data.report.breakdown.cache_savings.priced_tokens = 7;
    assert!(super::super::history::mobile_report(&data, 0, 172800).savings_partial);
    assert!(!serde_json::to_string(&report)
        .unwrap()
        .contains("private account"));
}
