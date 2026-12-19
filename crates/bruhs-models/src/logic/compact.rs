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
mod tests;
