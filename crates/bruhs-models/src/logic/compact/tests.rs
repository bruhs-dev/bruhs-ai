use super::*;

#[test]
fn the_reported_window_beats_the_summed_estimate() {
    // A two-request turn: 96.4k summed, 49.2k actually in the window.
    assert_eq!(window_tokens(Some(49_191), 4, 74_003, 22_447), 49_191);
    assert_eq!(window_tokens(None, 4, 74_003, 22_447), 96_454);
}

#[test]
fn autocompact_keeps_only_the_cli_range() {
    assert_eq!(autocompact_tokens(""), None);
    assert_eq!(autocompact_tokens("99999"), None);
    assert_eq!(autocompact_tokens("100000"), Some(100_000));
    assert_eq!(autocompact_tokens(" 300000 "), Some(300_000));
    assert_eq!(autocompact_tokens("1000001"), None);
    assert_eq!(autocompact_flag(Some("nope")), None);
    assert_eq!(autocompact_flag(None), None);
    assert_eq!(autocompact_flag(Some("300000")).as_deref(), Some("300000"));
}

#[test]
fn saved_choices_from_earlier_builds_load_to_the_closest_option() {
    assert_eq!(IdleSummary::parse("return"), IdleSummary::Offer);
    assert_eq!(IdleSummary::parse("before"), IdleSummary::WhileWarm);
    assert_eq!(IdleSummary::parse("never"), IdleSummary::Off);
    assert_eq!(IdleSummary::parse(""), IdleSummary::Offer);
    assert_eq!(IdleSummary::parse("someday"), IdleSummary::Offer);
}

#[test]
fn choices_save_under_their_own_names_and_load_back() {
    for (choice, stored) in [
        (IdleSummary::Offer, "offer"),
        (IdleSummary::WhileWarm, "warm"),
        (IdleSummary::Off, "off"),
    ] {
        assert_eq!(choice.as_str(), stored);
        assert_eq!(IdleSummary::parse(stored), choice);
    }
}

#[test]
fn the_floor_matches_the_cli_idle_compaction_default() {
    assert_eq!(
        IDLE_TOKEN_FLOOR, 200_000,
        "the documented default of CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS"
    );
}

#[test]
fn the_lead_is_one_poll_plus_turn_start_plus_the_last_reply() {
    let poll_ms = IDLE_POLL.as_secs_f64() * 1000.0;
    assert_eq!(poll_ms, 30_000.0);
    assert_eq!(TURN_START_BUDGET_MS, 30_000.0);
    assert_eq!(LAST_REPLY_BUDGET_MS, 30_000.0);
    assert_eq!(
        SUMMARY_LEAD_MS,
        poll_ms + TURN_START_BUDGET_MS + LAST_REPLY_BUDGET_MS
    );
}

#[test]
fn some_poll_starts_the_summary_in_time_at_any_phase() {
    let poll_ms = IDLE_POLL.as_secs_f64() * 1000.0;
    for window in [CACHE_API_MS, CACHE_OAUTH_MS] {
        for whole_second_phase in 0..30u32 {
            let mut tick = f64::from(whole_second_phase) * 1000.0;
            let mut first_due = None;
            while tick < window {
                if warm_summary_due(IdleSummary::WhileWarm, IDLE_TOKEN_FLOOR, tick, window) {
                    first_due = Some(tick);
                    break;
                }
                tick += poll_ms;
            }
            let due = first_due.expect("a poll lands inside the lead");
            assert!(
                due + TURN_START_BUDGET_MS + LAST_REPLY_BUDGET_MS <= window,
                "phase {whole_second_phase}: due at {due} in window {window}: the resumed \
                     turn must reach the API before the cache lapses, even after a last \
                     reply that took the whole allowance"
            );
        }
    }
}

#[test]
fn the_offer_and_the_warm_summary_use_the_floor_and_the_window() {
    let over = IDLE_TOKEN_FLOOR;
    let under = IDLE_TOKEN_FLOOR - 1;
    let window = CACHE_OAUTH_MS;
    assert!(!summary_offer_due(
        IdleSummary::Offer,
        over,
        window - 1.0,
        window
    ));
    assert!(summary_offer_due(IdleSummary::Offer, over, window, window));
    assert!(!summary_offer_due(
        IdleSummary::Offer,
        under,
        window,
        window
    ));
    assert!(!summary_offer_due(IdleSummary::Off, over, window, window));
    assert!(!summary_offer_due(
        IdleSummary::WhileWarm,
        over,
        window,
        window
    ));
    let start = window - SUMMARY_LEAD_MS;
    assert!(!warm_summary_due(
        IdleSummary::WhileWarm,
        over,
        start - 1.0,
        window
    ));
    assert!(warm_summary_due(
        IdleSummary::WhileWarm,
        over,
        start,
        window
    ));
    assert!(!warm_summary_due(
        IdleSummary::WhileWarm,
        over,
        window,
        window
    ));
    assert!(!warm_summary_due(
        IdleSummary::WhileWarm,
        under,
        start,
        window
    ));
    assert!(!warm_summary_due(IdleSummary::Offer, over, start, window));
    assert!(!warm_summary_due(IdleSummary::Off, over, start, window));
    assert_eq!(cache_window_ms(false), CACHE_OAUTH_MS);
    assert_eq!(cache_window_ms(true), CACHE_API_MS);
}
