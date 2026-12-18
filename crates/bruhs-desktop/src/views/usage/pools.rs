//! The desktop's side of pooled subscription limits (BNLE-123). The rules
//! (capacity, refills, pace) live in `bruhs_models::logic::usage_pools`,
//! shared with the server's Subscription limits cards; this module adds the
//! wording, which needs the local clock.
use bruhs_models::agent_extensions::{QuotaWindow, UsageLimitAccount};
use bruhs_models::logic::usage_pools::{self as rules, Member, Outlook, Pool, Pools};

pub(super) use rules::{percent, Period};

/// One provider's pools, with Cursor's cards as the server decides them.
pub(super) fn collect(provider: &str, accounts: &[&UsageLimitAccount], now: i64) -> Pools {
    let mut built = rules::build_pools(accounts, now);
    if provider == "Cursor" {
        built.pools = rules::cursor_cards(built.pools);
    }
    built
}

/// A wall-clock time, with as much date as it needs to be unambiguous.
pub(crate) fn clock(at: i64, now: i64) -> String {
    let (Some(date), Some(today)) = (
        bruhs_time::Timestamp::from_secs(at),
        bruhs_time::Timestamp::from_secs(now),
    ) else {
        return String::new();
    };
    let (date, today) = (date.to_local(), today.to_local());
    let time = crate::clock_format::pattern();
    let pattern = if date.date() == today.date() {
        time.to_owned()
    } else if at - now < 6 * 86_400 {
        format!("%a {time}")
    } else {
        format!("%b %-d, {time}")
    };
    date.format(&pattern).to_string()
}

fn says(outlook: Option<Outlook>, refill: &str, now: i64) -> Option<(String, bool)> {
    let outlook = outlook?;
    let short = matches!(outlook, Outlook::RunsOut { .. });
    Some((
        rules::outlook_text(&outlook, refill, |at| clock(at, now)),
        short,
    ))
}

/// The pool's outlook, and whether it runs out before capacity comes back.
pub(super) fn pool_outlook(pool: &Pool, now: i64) -> Option<(String, bool)> {
    let refill = if pool.members.len() > 1 {
        "the next refill"
    } else {
        "reset"
    };
    says(rules::outlook(pool, now), refill, now)
}

/// One account's outlook on its own, to its own reset.
pub(super) fn account_outlook(member: &Member, now: i64) -> Option<String> {
    says(rules::account_outlook(member, now), "reset", now).map(|(text, _)| text)
}

/// The next refill of a pool with more than one account.
pub(super) fn refill_line(pool: &Pool, now: i64) -> Option<String> {
    let next = pool.next.filter(|_| pool.members.len() > 1)?;
    Some(format!(
        "{}% comes back at {}",
        percent(next.adds),
        clock(next.at, now)
    ))
}

/// Said under a pooled card whose accounts all count as 1.
pub(super) fn equal_note(pool: &Pool) -> Option<&'static str> {
    (pool.equal && pool.members.len() > 1)
        .then_some("Accounts count equally: their plan sizes aren’t published.")
}

/// One window shown on its own (thread details, usage hubs), to its reset.
pub(crate) fn window_outlook(window: &QuotaWindow, now: i64) -> Option<String> {
    says(rules::window_outlook(window, now), "reset", now).map(|(text, _)| text)
}
