use super::*;
use ::core::prelude::v1::test;
use bruhs_models::agent_extensions::{
    QuotaWindow, SharedUsageHistory, UsageCreditChoice, UsageEstimate, UsageHistoryBreakdown,
    UsageLimitAccount, UsageSpeed, UsageTotal,
};

fn account(name: &str, plan: &str, used: f64, reset: i64) -> UsageLimitAccount {
    UsageLimitAccount {
        provider: "Codex".into(),
        label: name.into(),
        email: None,
        workspace: None,
        on_device: true,
        via: vec![],
        zero_spend_cap: false,
        plan: Some(plan.into()),
        sources: vec!["This computer".into()],
        windows: vec![QuotaWindow {
            window_id: None,
            provider: "codex".into(),
            account: name.into(),
            name: "primary".into(),
            used_percent: used,
            duration_minutes: Some(300),
            resets_at: Some(reset),
            observed_at: reset - 300,
        }],
        credits: 0,
        reset: None,
    }
}

#[test]
fn pooled_limits_count_unpublished_plans_equally_and_order_accounts_by_name() {
    let b = account("second", "pro", 75., 900);
    let a = account("First", "plus", 25., 1000);
    let built = pools::collect("Codex", &[&b, &a], 800);
    assert_eq!(built.order, [1, 0]);
    let pool = &built.pools[0];
    assert!(
        pool.equal,
        "OpenAI publishes no ratio between Codex plans, so both count as 1"
    );
    assert_eq!(pools::percent(pool.left), 50);
    let next = pool.next.expect("a refill");
    assert_eq!(next.at, 900);
    assert_eq!(pools::percent(next.adds), 37);
    assert_eq!(
        pools::equal_note(pool),
        Some("Accounts count equally: their plan sizes aren’t published.")
    );
}

#[test]
fn grok_pools_read_the_period_from_the_window_id_or_an_older_name() {
    let grok = |id: Option<&str>, name: &str| {
        let mut a = account("Grok", "", 40., 1000);
        a.provider = "Grok".into();
        a.plan = None;
        a.windows[0].window_id = id.map(str::to_owned);
        a.windows[0].provider = "grok".into();
        a.windows[0].name = name.into();
        a.windows[0].duration_minutes = None;
        a
    };
    let periods = |a: &UsageLimitAccount| {
        let built = pools::collect("Grok", &[a], 800);
        built
            .pools
            .iter()
            .map(|pool| pool.period)
            .collect::<Vec<_>>()
    };
    assert!(periods(&grok(Some("weekly"), "Weekly limit")) == [pools::Period::Weekly]);
    assert!(periods(&grok(Some("monthly"), "Monthly limit")) == [pools::Period::Monthly]);
    assert!(periods(&grok(Some("period"), "Usage limit")) == [pools::Period::Other]);
    let report_from_an_older_release_on_another_environment = grok(Some("subscription"), "Weekly");
    assert!(
        periods(&report_from_an_older_release_on_another_environment) == [pools::Period::Weekly]
    );
}

#[test]
fn cursor_cards_use_cursors_own_pool_names() {
    let cursor = |windows: &[(&str, f64)]| {
        let mut a = account("Cursor", "", 0., 1000);
        a.provider = "Cursor".into();
        a.windows = windows
            .iter()
            .map(|&(id, used)| QuotaWindow {
                window_id: Some(id.into()),
                provider: "cursor".into(),
                account: "Cursor".into(),
                name: id.into(),
                used_percent: used,
                duration_minutes: None,
                resets_at: Some(1000),
                observed_at: 700,
            })
            .collect();
        pools::collect("Cursor", &[&a], 800)
            .pools
            .into_iter()
            .map(|pool| (pool.label, pool.description))
            .collect::<Vec<_>>()
    };
    let split = cursor(&[
        ("totalPercentUsed", 30.),
        ("autoPercentUsed", 20.),
        ("apiPercentUsed", 60.),
    ]);
    assert_eq!(
        split,
        [
            (
                "First-party models".to_owned(),
                Some("Composer, Auto and the other models Cursor lists as first-party.")
            ),
            (
                "Third-party models".to_owned(),
                Some("Models from other providers, such as Claude, GPT and Gemini.")
            ),
        ]
    );
    assert_eq!(
        cursor(&[("totalPercentUsed", 30.), ("autoPercentUsed", 30.)])[0].0,
        "Included usage"
    );
}

#[test]
fn a_pooled_card_projects_to_its_next_refill_in_words() {
    let now = 1_000_800;
    let two_hours_into_five_with_80_percent_used = now + 3 * 3600;
    let a = account(
        "solo",
        "plus",
        80.,
        two_hours_into_five_with_80_percent_used,
    );
    let built = pools::collect("Codex", &[&a], now);
    let (text, short) = pools::pool_outlook(&built.pools[0], now).expect("a pace");
    assert!(short);
    let the_last_20_percent_lasts = 1800;
    assert_eq!(
        text,
        format!(
            "Runs out around {}",
            pools::clock_with_enough_date_to_be_unambiguous(now + the_last_20_percent_lasts, now)
        )
    );
    let b = account("pair", "plus", 20., now + 3600);
    let built = pools::collect("Codex", &[&b], now);
    let (text, short) = pools::pool_outlook(&built.pools[0], now).expect("a pace");
    assert!(!short);
    assert_eq!(text, "About 75% left at reset");
}

#[gpui::test]
fn usage_shortcuts_only_change_periods_on_history_views(cx: &mut TestAppContext) {
    let usage = cx.new(UsageWindow::new);
    usage.update(cx, |view, cx| {
        let initial_period = view.period;
        let day = || UsageShortcut::from_command("usage.period.day").expect("Usage command");
        view.apply_shortcut(day(), cx);
        assert!(view.period == initial_period);

        view.apply_shortcut(UsageShortcut::View(View::Cost), cx);
        assert_eq!(view.view, View::Cost);
        view.apply_shortcut(day(), cx);
        assert!(view.period == Period::Last24h);

        view.open_filter = Some(Filter::Provider);
        assert!(!view.apply_shortcut(UsageShortcut::View(View::Limits), cx));
        assert_eq!(view.view, View::Cost);
        assert!(view.open_filter == Some(Filter::Provider));
    });
}

#[gpui::test]
fn usage_switches_between_limits_tokens_and_cost(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
    });
    let (usage, visual) = cx.add_window_view(|_, cx| {
        let mut view = UsageWindow::new(cx);
        let now = bruhs_time::Timestamp::now();
        let day = now.date().to_string();
        let turn = UsageTotal {
            turns: 1,
            input: 100,
            output: 25,
            estimated_usd: Some(0.4),
            ..UsageTotal::default()
        };
        view.providers = vec!["Codex".into(), "Claude".into()];
        let mut limit = account("Fixture", "plus", 25., now.as_secs() + 3600);
        limit.credits = 2;
        limit.reset = Some(UsageCreditChoice {
            handle: bruhs_models::Uuid::nil(),
            hub: "Fixture".into(),
            expires: now.as_secs() + 86400,
        });
        view.limits.finish(Ok(UsageLimitSnapshot {
            environments: vec!["This computer".into()],
            providers: view.providers.clone(),
            accounts: vec![limit],
            notices: vec![],
            external: vec![],
        }));
        view.history.finish(Ok(HistoryData {
            has_source: true,
            report: SharedUsageHistory {
                by_day: [(day.clone(), turn.clone())].into(),
                breakdown: UsageHistoryBreakdown {
                    by_day_provider: [(day, [("codex".into(), turn)].into())].into(),
                    cost_by_type: UsageEstimate {
                        input: 0.15,
                        output: 0.25,
                        ..Default::default()
                    },
                    cost_by_speed: [(UsageSpeed::Unknown, 0.4)].into(),
                    cli_costs: [(
                        "claude".into(),
                        bruhs_models::agent_extensions::CliCost { runs: 1, usd: 0.25 },
                    )]
                    .into(),
                    ..UsageHistoryBreakdown::default()
                },
                ..SharedUsageHistory::default()
            },
            ..HistoryData::default()
        }));
        view
    });
    visual.simulate_resize(size(px(1024.), px(760.)));
    visual.run_until_parked();
    let segment = visual.debug_bounds("usage-segment-0").expect("quota rail");
    let refresh = visual
        .debug_bounds("usage-refresh")
        .expect("refresh button");
    usage.update(visual, |view, cx| {
        bruhs_ui::motion::set_reduced_motion(false, cx);
        view.limits.loading = true;
        cx.notify();
    });
    visual.run_until_parked();
    assert_eq!(visual.debug_bounds("usage-refresh"), Some(refresh));
    assert_eq!(visual.debug_bounds("usage-segment-0"), Some(segment));
    usage.update(visual, |view, cx| {
        view.limits.loading = false;
        cx.notify();
    });
    visual.run_until_parked();
    visual.simulate_click(segment.center(), Modifiers::default());
    visual.run_until_parked();
    assert!(usage.read_with(visual, |view, _| view.selection.is_some()));
    let details = visual
        .debug_bounds("usage-account-popover")
        .expect("limit details");
    assert!(details.top() >= segment.bottom());
    assert!(details.right() <= px(1024.));
    assert!(visual.debug_bounds("usage-pool-outlook").is_some());
    assert!(visual.debug_bounds("usage-detail-Even pace").is_none());
    assert_eq!(visual.debug_bounds("usage-segment-0"), Some(segment));
    for selector in [
        "usage-detail-Plan",
        "usage-detail-Signed in",
        "usage-detail-Left",
        "usage-detail-Resets",
        "usage-detail-At this pace",
    ] {
        let row = visual.debug_bounds(selector).expect(selector);
        assert!(row.top() >= details.top() && row.bottom() <= details.bottom());
    }
    let use_reset = visual
        .debug_bounds("usage-credit-open")
        .expect("reset action");
    visual.simulate_click(use_reset.center(), Modifiers::default());
    assert!(usage.read_with(visual, |view, _| view.credit.confirming
        && !view.credit.pending));
    usage.update_in(visual, |view, window, cx| view.escape(window, cx));
    visual.run_until_parked();
    assert!(usage.read_with(visual, |view, _| view.selection.is_none()));
    assert!(visual.debug_bounds("usage-account-popover").is_none());
    for selector in ["usage-view-Tokens", "usage-view-Cost"] {
        let button = visual.debug_bounds(selector).expect("metric switch");
        visual.simulate_click(button.center(), Modifiers::default());
        visual.run_until_parked();
        assert!(visual.debug_bounds("usage-chart").is_some());
        assert_eq!(
            visual.debug_bounds("usage-cli-reported-cost").is_some(),
            selector == "usage-view-Cost"
        );
        assert!(visual.debug_bounds("usage-segment-0").is_none());
    }
    let by_day = visual
        .debug_bounds("usage-breakdown-Day")
        .expect("day breakdown");
    visual.simulate_click(by_day.center(), Modifiers::default());
    visual.run_until_parked();
    assert!(usage.read_with(visual, |view, _| view.breakdown == history::Breakdown::Day));
    assert!(visual.debug_bounds("usage-cost-breakdowns").is_some());
    assert!(visual.debug_bounds("usage-day-provider-codex").is_some());
    let by_model = visual
        .debug_bounds("usage-breakdown-Model")
        .expect("model breakdown");
    visual.simulate_click(by_model.center(), Modifiers::default());
    visual.run_until_parked();
    assert!(usage.read_with(visual, |view, _| view.breakdown
        == history::Breakdown::Model));
    visual.simulate_resize(size(px(460.), px(530.)));
    visual.run_until_parked();
    let chart = visual.debug_bounds("usage-chart").expect("compact chart");
    assert!(chart.right() <= px(460.));
    let summaries = visual
        .debug_bounds("usage-provider-summaries")
        .expect("compact provider summaries");
    assert!(chart.bottom() <= summaries.top());
    usage.update(visual, |view, cx| {
        let end = bruhs_time::Timestamp::now().as_secs();
        let hour = (end - 1).div_euclid(3600) * 3600;
        let entry = UsageTotal {
            turns: 1,
            unpriced_turns: 1,
            input: 100,
            ..UsageTotal::default()
        };
        view.period = Period::Last24h;
        view.history.finish(Ok(HistoryData {
            last_24h_ending_at: Some(end),
            has_source: true,
            report: SharedUsageHistory {
                by_hour: [(hour, entry.clone())].into(),
                breakdown: UsageHistoryBreakdown {
                    by_hour_provider: [(hour, [("codex".into(), entry)].into())].into(),
                    ..UsageHistoryBreakdown::default()
                },
                ..SharedUsageHistory::default()
            },
            ..HistoryData::default()
        }));
        cx.notify();
    });
    visual.run_until_parked();
    assert!(visual.debug_bounds("usage-chart").is_some());
    assert!(visual.debug_bounds("usage-breakdown-Hour").is_some());
}
