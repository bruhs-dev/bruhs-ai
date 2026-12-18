//! When a Claude thread should be summarized with `/compact`. Codex has no
//! equivalent, so callers keep the unavailable notice for that provider.
//!
//! Two separate mechanisms live here. Auto-compact is Claude Code's own
//! `--autocompact` window; an empty setting omits the flag. The idle summary
//! is Bruhs's: when a large Claude thread sits idle, its prompt cache lapses
//! and the next turn reprocesses the whole history uncached. Bruhs can offer a
//! summary at the next send, or summarize while the cache is still warm.
//!
//! Sources:
//! - Cache lifetimes, refresh on use, and "measured from the start of the
//!   request ... not from the end of its response":
//!   <https://platform.claude.com/docs/en/build-with-claude/prompt-caching>
//! - Which lifetime Claude Code requests on a subscription or an API key, and
//!   that a summary after the cache lapsed "reprocesses that history as
//!   uncached input": <https://code.claude.com/docs/en/prompt-caching>
//! - `/compact`: <https://code.claude.com/docs/en/context-window>

use std::time::Duration;

/// Context size, in tokens, below which an idle thread is left alone. This is
/// the default of Claude Code's own idle compaction threshold,
/// `CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS`
/// (<https://code.claude.com/docs/en/env-vars>), so a thread counts as large
/// by the same measure whether the CLI or Bruhs summarizes it. Bruhs does not
/// read a user override of that variable.
pub const IDLE_TOKEN_FLOOR: u64 = 200_000;

/// Claude Code requests a one-hour cache on a subscription within its plan
/// usage. Past the plan limit it drops to five minutes, which Bruhs cannot
/// see; the warm summary then starts after the cache lapsed and costs what
/// no summary would.
pub const CACHE_OAUTH_MS: f64 = 3_600_000.0;

/// Five minutes: an API key (`BRUHS_CLAUDE_USE_API_KEY=1`) gets the API's
/// default cache lifetime.
pub const CACHE_API_MS: f64 = 300_000.0;

/// How often the desktop checks the open thread for a due warm summary.
pub const IDLE_POLL: Duration = Duration::from_secs(30);

/// Budget from Bruhs submitting `/compact` to Claude Code sending its first
/// request: start the CLI, resume the session and connect its MCP servers.
/// Not measured; one poll period, so a slow start still fits the lead.
pub const TURN_START_BUDGET_MS: f64 = 30_000.0;

/// Bruhs's idle clock starts when the last turn finished, but the cache's
/// lifetime started when that turn's last request did, so the time spent
/// streaming the last reply is already gone. A reply that streamed longer
/// than this makes the summary start after the cache lapsed, which costs one
/// uncached read, the same as no summary; the budget only covers the usual
/// short closing reply.
pub const LAST_REPLY_BUDGET_MS: f64 = 30_000.0;

/// How long before the cache lapses a warm summary becomes due:
/// 30 s poll + 30 s turn start + 30 s last reply = 90 s. A due period of
/// at least one poll guarantees a check lands in it, and the latest such
/// check still leaves the start and reply budgets before the cache lapses.
/// The lead fits inside the shorter cache lifetime as well, which a
/// compile-time assertion checks.
pub const SUMMARY_LEAD_MS: f64 =
    IDLE_POLL.as_secs_f64() * 1000.0 + TURN_START_BUDGET_MS + LAST_REPLY_BUDGET_MS;

const _: () = assert!(SUMMARY_LEAD_MS < CACHE_API_MS);

/// Claude Code's auto-compact window takes a token count of at least 100000
/// (`CLAUDE_CODE_AUTO_COMPACT_WINDOW`,
/// <https://code.claude.com/docs/en/env-vars>). The top is the largest
/// context window Claude offers, one million tokens.
pub const AUTOCOMPACT_MIN: u64 = 100_000;
pub const AUTOCOMPACT_MAX: u64 = 1_000_000;

/// What Bruhs does with a Claude thread at or over [`IDLE_TOKEN_FLOOR`] once
/// it has been idle. Saved under `compact_idle` in the desktop state.
///
/// Bruhs keeps the user in charge of their context, so the default asks at
/// the moment it matters instead of summarizing on its own; summarizing ahead
/// is a choice for people who prefer the cheaper read; and turning it off
/// keeps every thread whole until Claude Code's own limits apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IdleSummary {
    /// Once the cache has lapsed, the next send summarizes first, and the
    /// context menu can keep the full thread for that send instead.
    #[default]
    Offer,
    /// Summarize the open thread shortly before its cache lapses, while the
    /// history can still be read from the cache.
    ///
    /// Only the thread on screen is checked, on every idle poll: a warm
    /// summary posts a visible `/compact` turn, which the user should see.
    /// It is skipped while anything else is going on in the thread (a turn,
    /// a queued prompt, a placement), since the summary would land between
    /// them, and whatever the user is typing stays in the composer.
    WhileWarm,
    /// Never summarize because of idle time. `/compact` still works.
    Off,
}

impl IdleSummary {
    /// Reads a saved choice. Builds before BNLE-123 saved `return`, `before`
    /// and `never`; each loads as the option that behaves the same. Anything
    /// else, or nothing, is the default.
    pub fn parse(stored: &str) -> Self {
        match stored {
            "warm" | "before" => Self::WhileWarm,
            "off" | "never" => Self::Off,
            _ => Self::Offer,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offer => "offer",
            Self::WhileWarm => "warm",
            Self::Off => "off",
        }
    }
}

/// `None` when the field is empty or outside Claude's range.
pub fn autocompact_tokens(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens: u64 = trimmed.parse().ok()?;
    (AUTOCOMPACT_MIN..=AUTOCOMPACT_MAX)
        .contains(&tokens)
        .then_some(tokens)
}

/// The `--autocompact` value, or `None` when the flag should be omitted.
pub fn autocompact_flag(raw: Option<&str>) -> Option<String> {
    raw.and_then(autocompact_tokens)
        .map(|tokens| tokens.to_string())
}

/// Input tokens plus cache reads and writes. Output tokens are the reply.
pub fn context_tokens(input: u64, cache_read: u64, cache_creation: u64) -> u64 {
    input
        .saturating_add(cache_read)
        .saturating_add(cache_creation)
}

/// How full the context window is after a turn: the provider's reported
/// window (`context`) when known, else the older estimate from the counts.
/// The estimate over-counts a turn with several model requests, because a
/// turn's counts are summed over its requests.
pub fn window_tokens(
    context: Option<u64>,
    input: u64,
    cache_read: u64,
    cache_creation: u64,
) -> u64 {
    context.unwrap_or_else(|| context_tokens(input, cache_read, cache_creation))
}

pub fn cache_window_ms(api_key_opt_in: bool) -> f64 {
    if api_key_opt_in {
        CACHE_API_MS
    } else {
        CACHE_OAUTH_MS
    }
}

/// The send offers a summary: the thread is large and has been idle for at
/// least a whole cache lifetime.
pub fn summary_offer_due(mode: IdleSummary, tokens: u64, idle_for_ms: f64, window_ms: f64) -> bool {
    mode == IdleSummary::Offer && tokens >= IDLE_TOKEN_FLOOR && idle_for_ms >= window_ms
}

/// A warm summary is due: the thread is large and the cache lapses within
/// [`SUMMARY_LEAD_MS`]. Once the cache has lapsed it is too late to be cheap.
pub fn warm_summary_due(mode: IdleSummary, tokens: u64, idle_for_ms: f64, window_ms: f64) -> bool {
    if mode != IdleSummary::WhileWarm || tokens < IDLE_TOKEN_FLOOR {
        return false;
    }
    let start = window_ms - SUMMARY_LEAD_MS;
    idle_for_ms >= start && idle_for_ms < window_ms
}

#[cfg(test)]
mod tests {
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
}
