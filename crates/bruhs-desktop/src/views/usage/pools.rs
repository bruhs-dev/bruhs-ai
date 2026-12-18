use bruhs_models::agent_extensions::{QuotaWindow, UsageLimitAccount};
use bruhs_models::logic::usage_pools::{self as rules, Member, Outlook, Pool, Pools};

pub(super) use rules::{percent, Period};

pub(super) fn collect(provider: &str, accounts: &[&UsageLimitAccount], now: i64) -> Pools {
    let mut built = rules::build_pools(accounts, now);
    if provider == "Cursor" {
        built.pools = rules::cursor_cards(built.pools);
    }
    built
}

pub(crate) fn clock_with_enough_date_to_be_unambiguous(at: i64, now: i64) -> String {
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
    let runs_out_before_capacity_comes_back = matches!(outlook, Outlook::RunsOut { .. });
    Some((
        rules::outlook_text(&outlook, refill, |at| {
            clock_with_enough_date_to_be_unambiguous(at, now)
        }),
        runs_out_before_capacity_comes_back,
    ))
}

pub(super) fn pool_outlook(pool: &Pool, now: i64) -> Option<(String, bool)> {
    let refill = if pool.members.len() > 1 {
        "the next refill"
    } else {
        "reset"
    };
    says(rules::outlook(pool, now), refill, now)
}

pub(super) fn account_outlook(member: &Member, now: i64) -> Option<String> {
    says(rules::account_outlook(member, now), "reset", now).map(|(text, _)| text)
}

pub(super) fn refill_line(pool: &Pool, now: i64) -> Option<String> {
    let next = pool.next.filter(|_| pool.members.len() > 1)?;
    Some(format!(
        "{}% comes back at {}",
        percent(next.adds),
        clock_with_enough_date_to_be_unambiguous(next.at, now)
    ))
}

pub(super) fn equal_note(pool: &Pool) -> Option<&'static str> {
    (pool.equal && pool.members.len() > 1)
        .then_some("Accounts count equally: their plan sizes aren’t published.")
}

pub(crate) fn window_outlook(window: &QuotaWindow, now: i64) -> Option<String> {
    says(rules::window_outlook(window, now), "reset", now).map(|(text, _)| text)
}
