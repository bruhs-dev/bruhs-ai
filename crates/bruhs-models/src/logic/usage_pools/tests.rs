use super::*;

const HOUR: i64 = 3600;
const NOW: i64 = 1_000_800;

#[test]
fn now_sits_on_a_quarter_hour_so_rounded_clock_times_stay_exact() {
    assert_eq!(NOW % QUARTER_HOUR, 0);
}

fn account(provider: &str, label: &str, windows: Vec<QuotaWindow>) -> UsageLimitAccount {
    UsageLimitAccount {
        provider: provider.into(),
        label: label.into(),
        email: None,
        workspace: None,
        on_device: true,
        via: vec![],
        zero_spend_cap: false,
        plan: None,
        sources: vec!["This computer".into()],
        windows,
        credits: 0,
        reset: None,
    }
}

fn planned(mut account: UsageLimitAccount, plan: &str) -> UsageLimitAccount {
    account.plan = Some(plan.into());
    account
}

struct W {
    minutes: Option<u32>,
    resets_in: Option<i64>,
    id: Option<&'static str>,
}

const DEFAULT: W = W {
    minutes: Some(300),
    resets_in: Some(HOUR),
    id: None,
};

fn window(provider: &str, name: &str, used: f64, w: W) -> QuotaWindow {
    QuotaWindow {
        window_id: w.id.map(str::to_owned),
        provider: provider.into(),
        account: String::new(),
        name: name.into(),
        used_percent: used,
        duration_minutes: w.minutes,
        resets_at: w.resets_in.map(|seconds| NOW + seconds),
        observed_at: NOW,
    }
}

fn claude(name: &str, used: f64) -> QuotaWindow {
    window("Claude", name, used, DEFAULT)
}

fn resets(name: &str, used: f64, resets_in: i64) -> QuotaWindow {
    window(
        "Claude",
        name,
        used,
        W {
            resets_in: Some(resets_in),
            ..DEFAULT
        },
    )
}

fn week(provider: &str, name: &str, used: f64, resets_in: i64) -> QuotaWindow {
    window(
        provider,
        name,
        used,
        W {
            minutes: Some(10080),
            resets_in: Some(resets_in),
            id: None,
        },
    )
}

fn pools(accounts: &[UsageLimitAccount]) -> Pools {
    build_pools(&accounts.iter().collect::<Vec<_>>(), NOW)
}

fn pool(pools: &Pools, period: Period) -> &Pool {
    pools
        .pools
        .iter()
        .find(|pool| pool.period == period)
        .expect("pool for period")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn provider_window_lengths_name_the_period() {
    let length = |provider: &str, name: &str, minutes: Option<u32>, id: Option<&'static str>| {
        period(&window(
            provider,
            name,
            0.,
            W {
                minutes,
                id,
                ..DEFAULT
            },
        ))
    };
    assert_eq!(
        length("Claude", "five_hour", Some(300), None),
        Period::Session
    );
    assert_eq!(
        length("Claude", "seven_day", Some(10080), None),
        Period::Weekly
    );
    assert_eq!(
        length("Claude", "seven_day_opus", Some(10080), None),
        Period::Weekly
    );
    assert_eq!(length("Codex", "primary", Some(300), None), Period::Session);
    assert_eq!(
        length("Codex", "secondary", Some(10080), None),
        Period::Weekly
    );
    assert_eq!(length("Codex", "individual", None, None), Period::Monthly);
    assert_eq!(length("Cursor", "Total", None, None), Period::Monthly);
    assert_eq!(length("Grok", "weekly", None, None), Period::Weekly);
    assert_eq!(
        length("Grok", "SuperGrok", None, Some("monthly")),
        Period::Monthly,
        "Grok names its period in the window id; older reports put it in the name"
    );
    assert_eq!(
        length("Grok", "Weekly", None, Some("period")),
        Period::Weekly
    );
    assert_eq!(
        length("Grok", "Usage limit", None, Some("period")),
        Period::Other
    );
    assert_eq!(
        length("Grok", "Weekly", None, Some("subscription")),
        Period::Weekly
    );
}

#[test]
fn one_account_left_is_what_the_provider_reports_rounded_down() {
    let built = pools(&[account("Claude", "a", vec![claude("five_hour", 37.4)])]);
    assert_eq!(percent(pool(&built, Period::Session).left), 62);
}

#[test]
fn pooled_left_is_capacity_weighted_by_plan_size_when_every_plan_is_known() {
    let pro = planned(
        account("Claude", "pro", vec![claude("five_hour", 100.)]),
        "pro",
    );
    let max = planned(
        account("Claude", "max", vec![claude("five_hour", 0.)]),
        "max",
    );
    let built = pools(&[pro, max]);
    let session = pool(&built, Period::Session);
    assert!(!session.equal);
    let (pro_size, max_size_as_published_by_anthropic) = (1., 5.);
    let (pro_left, max_left) = (0., 1.);
    let expected_left = (pro_size * pro_left + max_size_as_published_by_anthropic * max_left)
        / (pro_size + max_size_as_published_by_anthropic);
    assert!(close(session.left, expected_left));
    assert!(close(expected_left, 5. / 6.));
}

#[test]
fn accounts_count_equally_when_any_plan_size_is_unknown() {
    let pro = planned(
        account("Claude", "pro", vec![claude("five_hour", 100.)]),
        "pro",
    );
    let team = planned(
        account("Claude", "team", vec![claude("five_hour", 0.)]),
        "team",
    );
    let built = pools(&[pro, team]);
    let session = pool(&built, Period::Session);
    assert!(session.equal);
    assert!(close(session.left, 0.5));
}

#[test]
fn codex_windows_pool_by_period_whatever_slot_reports_them() {
    let plus = account(
        "Codex",
        "plus",
        vec![
            window("Codex", "primary", 20., DEFAULT),
            week("Codex", "secondary", 40., 3 * 24 * HOUR),
        ],
    );
    let pro = account(
        "Codex",
        "pro",
        vec![week("Codex", "primary", 10., 2 * 24 * HOUR)],
    );
    let built = pools(&[plus, pro]);
    let shape: Vec<_> = built
        .pools
        .iter()
        .map(|pool| (pool.period, pool.members.len()))
        .collect();
    assert_eq!(shape, [(Period::Session, 1), (Period::Weekly, 2)]);
}

#[test]
fn other_providers_keep_windows_with_different_ids_apart() {
    let a = account(
        "Claude",
        "a",
        vec![
            week("Claude", "seven_day", 10., HOUR),
            week("Claude", "seven_day_opus", 50., HOUR),
        ],
    );
    let built = pools(&[a]);
    let labels: Vec<_> = built.pools.iter().map(|pool| pool.label.as_str()).collect();
    assert_eq!(labels, ["Weekly", "Weekly (opus)"]);
}

#[test]
fn accounts_keep_a_stable_order_by_name_not_by_reset_time() {
    let b = account("Claude", "b@x", vec![resets("five_hour", 0., 60)]);
    let a = account("Claude", "A@x", vec![resets("five_hour", 0., 4 * HOUR)]);
    assert_eq!(pools(&[b, a]).order, [1, 0]);
}

#[test]
fn an_exhausted_weekly_limit_empties_the_session_until_the_week_resets() {
    let a = account(
        "Claude",
        "a",
        vec![
            resets("five_hour", 30., HOUR),
            week("Claude", "seven_day", 100., 5 * HOUR),
        ],
    );
    let built = pools(&[a]);
    let m = &pool(&built, Period::Session).members[&0];
    assert!(close(m.left, 0.));
    assert_eq!(m.refill_at, Some(NOW + 5 * HOUR));
    assert!(close(m.refill_to, 1.));
    assert_eq!(m.waits_on, Some(1));
}

#[test]
fn a_session_that_resets_after_the_week_refills_only_what_it_has_left() {
    let a = account(
        "Codex",
        "a",
        vec![
            window(
                "Codex",
                "primary",
                30.,
                W {
                    resets_in: Some(4 * HOUR),
                    ..DEFAULT
                },
            ),
            week("Codex", "secondary", 100., HOUR),
        ],
    );
    let built = pools(&[a]);
    let m = &pool(&built, Period::Session).members[&0];
    assert_eq!(m.refill_at, Some(NOW + HOUR));
    assert!(close(m.refill_to, 0.7));
}

#[test]
fn a_full_session_behind_a_full_week_refills_when_the_session_resets() {
    let a = account(
        "Codex",
        "a",
        vec![
            window(
                "Codex",
                "primary",
                100.,
                W {
                    resets_in: Some(4 * HOUR),
                    ..DEFAULT
                },
            ),
            week("Codex", "secondary", 100., HOUR),
        ],
    );
    let built = pools(&[a]);
    let m = &pool(&built, Period::Session).members[&0];
    assert_eq!(m.refill_at, Some(NOW + 4 * HOUR));
    assert!(close(m.refill_to, 1.));
}

#[test]
fn the_next_refill_is_the_earliest_reset_that_adds_capacity_in_pool_share() {
    let built = pools(&[
        account("Claude", "a", vec![resets("five_hour", 80., 2 * HOUR)]),
        account("Claude", "b", vec![resets("five_hour", 40., HOUR)]),
        account("Claude", "c", vec![resets("five_hour", 0., 30 * 60)]),
    ]);
    let next = pool(&built, Period::Session).next.expect("a refill");
    assert_eq!(next.at, NOW + HOUR);
    assert!(close(next.adds, 0.4 / 3.));
}

#[test]
fn accounts_that_reset_together_refill_together() {
    let built = pools(&[
        account("Claude", "a", vec![resets("five_hour", 80., HOUR)]),
        account("Claude", "b", vec![resets("five_hour", 40., HOUR)]),
    ]);
    let next = pool(&built, Period::Session).next.expect("a refill");
    assert!(close(next.adds, 0.6));
}

#[test]
fn pace_needs_a_twentieth_of_the_window_behind_it() {
    let ten_minutes_into_a_five_hour_window = 5 * HOUR - 600;
    let built = pools(&[account(
        "Claude",
        "a",
        vec![resets(
            "five_hour",
            30.,
            ten_minutes_into_a_five_hour_window,
        )],
    )]);
    assert_eq!(outlook(pool(&built, Period::Session), NOW), None);
}

#[test]
fn a_pace_that_empties_the_pool_before_the_refill_says_when_to_the_quarter_hour() {
    let two_hours_into_five_with_80_percent_used_at_40_an_hour = 3 * HOUR;
    let built = pools(&[account(
        "Claude",
        "a",
        vec![resets(
            "five_hour",
            80.,
            two_hours_into_five_with_80_percent_used_at_40_an_hour,
        )],
    )]);
    let the_last_20_percent_lasts = 30 * 60;
    assert_eq!(
        outlook(pool(&built, Period::Session), NOW),
        Some(Outlook::RunsOut {
            at: NOW + the_last_20_percent_lasts,
            refill_at: NOW + 3 * HOUR
        })
    );
}

#[test]
fn a_pace_that_lasts_to_the_refill_says_what_will_be_left_to_five_points() {
    let four_hours_in_with_20_percent_used_at_5_an_hour = HOUR;
    let built = pools(&[account(
        "Claude",
        "a",
        vec![resets(
            "five_hour",
            20.,
            four_hours_in_with_20_percent_used_at_5_an_hour,
        )],
    )]);
    let Some(Outlook::Lasts { left, refill_at }) = outlook(pool(&built, Period::Session), NOW)
    else {
        panic!("the pool lasts");
    };
    assert!(close(left, 0.75), "one hour to go at 5% an hour leaves 75%");
    assert_eq!(refill_at, NOW + HOUR);
}

#[test]
fn pooled_pace_is_the_capacity_weighted_sum_of_account_paces() {
    let pro = planned(
        account("Claude", "pro", vec![resets("five_hour", 100., 3 * HOUR)]),
        "pro",
    );
    let max = planned(
        account("Claude", "max", vec![resets("five_hour", 20., 3 * HOUR)]),
        "max",
    );
    let built = pools(&[pro, max]);
    let (pro_per_hour, max_per_hour) = (0.5, 0.1);
    let pool_per_hour = (1. * pro_per_hour + 5. * max_per_hour) / 6.;
    let pool_left_now = (0. + 5. * 0.8) / 6.;
    let hours_until_empty = pool_left_now / pool_per_hour;
    assert!(close(pool_per_hour, 1. / 6.));
    assert!(close(pool_left_now, 2. / 3.));
    assert!(
        hours_until_empty > 3.,
        "empties after the three-hour refill"
    );
    let Some(Outlook::Lasts { left, .. }) = outlook(pool(&built, Period::Session), NOW) else {
        panic!("the pool lasts");
    };
    assert!(
        close(left, 0.15),
        "what is left at the refill, 1/6, is reported to five points"
    );
}

#[test]
fn an_account_on_its_own_projects_against_its_own_reset() {
    let pro = planned(
        account("Claude", "pro", vec![resets("five_hour", 80., 3 * HOUR)]),
        "pro",
    );
    let max = planned(
        account("Claude", "max", vec![resets("five_hour", 0., 3 * HOUR)]),
        "max",
    );
    let built = pools(&[pro, max]);
    let m = &pool(&built, Period::Session).members[&0];
    assert_eq!(
        account_outlook(m, NOW),
        Some(Outlook::RunsOut {
            at: NOW + 30 * 60,
            refill_at: NOW + 3 * HOUR
        })
    );
}

#[test]
fn a_window_on_its_own_projects_to_its_reset() {
    assert_eq!(
        window_outlook(&resets("five_hour", 80., 3 * HOUR), NOW),
        Some(Outlook::RunsOut {
            at: NOW + 30 * 60,
            refill_at: NOW + 3 * HOUR
        })
    );
    assert_eq!(
        window_outlook(&resets("five_hour", 30., 5 * HOUR - 600), NOW),
        None
    );
}

#[test]
fn the_outlook_reads_as_a_time_or_a_share_left() {
    let clock = |at: i64| format!("at {at}");
    let runs_out = Outlook::RunsOut {
        at: 5,
        refill_at: 9,
    };
    assert_eq!(
        outlook_text(&runs_out, "reset", clock),
        "Runs out around at 5"
    );
    let lasts = Outlook::Lasts {
        left: 0.4,
        refill_at: 9,
    };
    assert_eq!(
        outlook_text(&lasts, "the next refill", clock),
        "About 40% left at the next refill"
    );
    assert_eq!(
        percent(0.29),
        29,
        "0.29 × 100 is 28.999…: float noise doesn't cost a point"
    );
    assert_eq!(percent(0.629), 62);
}

fn cursor(windows: &[(&'static str, f64)]) -> Vec<String> {
    let windows = windows
        .iter()
        .map(|&(id, used)| {
            window(
                "Cursor",
                id,
                used,
                W {
                    minutes: None,
                    id: Some(id),
                    ..DEFAULT
                },
            )
        })
        .collect();
    let built = pools(&[account("Cursor", "a", windows)]);
    let cards = cursor_cards(built.pools);
    assert!(cards.iter().all(|card| card.description.is_some()));
    cards.into_iter().map(|card| card.label).collect()
}

#[test]
fn cursor_shows_its_split_pools_and_drops_the_total_they_add_up_to() {
    assert_eq!(
        cursor(&[
            ("totalPercentUsed", 30.),
            ("autoPercentUsed", 20.),
            ("apiPercentUsed", 60.)
        ]),
        ["First-party models", "Third-party models"]
    );
}

#[test]
fn cursor_with_one_shared_pool_shows_one_card_for_included_usage() {
    assert_eq!(
        cursor(&[("totalPercentUsed", 30.), ("autoPercentUsed", 30.)]),
        ["Included usage"]
    );
    assert_eq!(cursor(&[("totalPercentUsed", 30.)]), ["Included usage"]);
}

#[test]
fn cursor_keeps_the_total_when_only_one_split_pool_differs_from_it() {
    assert_eq!(
        cursor(&[("totalPercentUsed", 30.), ("autoPercentUsed", 10.)]),
        ["Included usage", "First-party models"]
    );
}
