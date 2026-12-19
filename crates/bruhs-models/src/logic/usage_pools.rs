//! Pooled subscription limits (BNLE-123): the Bruhs rules for capacity,
//! refills and pace that the server's Subscription limits cards follow
//! (`bruhs-server/src/routes/agent_extensions/pools.js` and `pool_math.js`),
//! so the desktop draws the same cards from the same reports. Each adds its
//! own wording; the desktop's needs the local clock.
//!
//! A pool is what a person can draw on for one kind of limit across every
//! account they have signed in with one provider. Each account brings its
//! plan's size: 1, or the ratio the provider publishes. If any size in a
//! pool is unknown, every account counts as 1.
//!
//! - pool left = Σ size × left / Σ size, left = 1 − used as reported;
//! - a reset adds size × (left after the reset − left now) / Σ size;
//! - pace = share used ÷ time the window has been open, none until a
//!   twentieth of the window has passed, pooled as Σ size × pace / Σ size;
//! - the projection runs only to the next refill and says when the pool runs
//!   out (to the quarter hour) or how much is left then (to five points).
//!
//! Measured shares round down; projections round to the nearest step.

use crate::agent_extensions::{QuotaWindow, UsageLimitAccount};
use crate::num::{ToFloatLossy as _, ToIntSaturating as _};
use std::collections::BTreeMap;

/// A pace needs this share of its window behind it before it says anything.
pub const PACE_MIN_ELAPSED: f64 = 0.05;
const QUARTER_HOUR: i64 = 15 * 60;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Period {
    Session,
    Weekly,
    Monthly,
    Other,
}

impl Period {
    pub fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
            Self::Other => "Other",
        }
    }
}

/// The period a window meters, from the provider's window ids and lengths:
/// 300 minutes is the five-hour session, 10080 a week, 43200 a 30-day month.
/// Grok's window id is its period; reports from before ids named it in the
/// window name.
pub fn period(window: &QuotaWindow) -> Period {
    let provider = window.provider.to_lowercase();
    let name = window.name.to_lowercase();
    let minutes = window.duration_minutes;
    match provider.as_str() {
        "cursor" => return Period::Monthly,
        "grok" => {
            let id = window
                .window_id
                .as_deref()
                .filter(|id| matches!(*id, "weekly" | "monthly"))
                .unwrap_or(&name);
            return match id {
                "weekly" => Period::Weekly,
                "monthly" => Period::Monthly,
                _ => Period::Other,
            };
        }
        "codex" => {
            return if name == "individual" || minutes.is_some_and(|m| m >= 43200) {
                Period::Monthly
            } else if minutes.is_some_and(|m| m >= 10080) {
                Period::Weekly
            } else {
                Period::Session
            };
        }
        _ => {}
    }
    if minutes == Some(300) || matches!(name.as_str(), "session" | "5-hour" | "five_hour") {
        Period::Session
    } else if minutes == Some(10080) || name.starts_with("weekly") || name.starts_with("seven_day")
    {
        Period::Weekly
    } else if minutes == Some(43200) || name.starts_with("monthly") || name == "go · monthly" {
        Period::Monthly
    } else {
        Period::Other
    }
}

/// The card title for a window: generic names say nothing the period
/// doesn't, scoped ones keep their scope in brackets.
pub fn label(window: &QuotaWindow, period: Period) -> String {
    const GENERIC: [&str; 8] = [
        "primary",
        "secondary",
        "session",
        "5-hour",
        "five hour",
        "seven day",
        "weekly",
        "monthly",
    ];
    if window.provider.eq_ignore_ascii_case("codex") && window.name == "individual" {
        return "Monthly credits".into();
    }
    if let Some(scope) = window
        .name
        .strip_prefix("seven_day_")
        .filter(|scope| !scope.is_empty())
    {
        return format!("Weekly ({})", scope.replace('_', " "));
    }
    let name = window.name.replace('_', " ");
    if period != Period::Other && GENERIC.contains(&name.to_lowercase().as_str()) {
        return period.label().into();
    }
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// An account's plan size, only where the provider publishes a ratio.
/// Anthropic sells Max as 5x and 20x Pro's per-session usage; OpenAI
/// publishes no ratio between Codex plans.
pub fn plan_size(account: &UsageLimitAccount, period: Period) -> Option<f64> {
    let plan = account.plan.as_deref()?.to_lowercase();
    match (account.provider.as_str(), period, plan.as_str()) {
        ("Claude", Period::Session, "pro") => Some(1.),
        ("Claude", Period::Session, "max") => Some(5.),
        ("Claude", Period::Session, "ultra") => Some(20.),
        _ => None,
    }
}

fn pool_key(account: &UsageLimitAccount, window: &QuotaWindow, period: Period) -> String {
    if account.provider == "Codex" {
        return period.label().into();
    }
    let id = window
        .window_id
        .clone()
        .unwrap_or_else(|| label(window, period));
    format!("{}/{id}", period.label())
}

fn all_model_weekly_window_capping_sessions(account: &UsageLimitAccount) -> Option<usize> {
    account.windows.iter().position(|window| {
        period(window) == Period::Weekly
            && match account.provider.as_str() {
                "Codex" => true,
                "Claude" => matches!(window.name.to_lowercase().as_str(), "weekly" | "seven_day"),
                _ => false,
            }
    })
}

fn share(used: f64) -> f64 {
    (1. - used / 100.).clamp(0., 1.)
}

fn member(
    account: &UsageLimitAccount,
    index: usize,
    period: Period,
    size: f64,
    now: i64,
) -> Member {
    let window = &account.windows[index];
    let mut m = Member {
        window: index,
        size,
        used_percent: window.used_percent,
        left: share(window.used_percent),
        resets_at: window.resets_at,
        length: window
            .duration_minutes
            .filter(|minutes| *minutes > 0)
            .map(|minutes| i64::from(minutes) * 60),
        refill_at: window.resets_at,
        refill_to: 1.,
        waits_on: None,
        adds: 0.,
    };
    let Some(cap) = (period == Period::Session)
        .then(|| all_model_weekly_window_capping_sessions(account))
        .flatten()
    else {
        return m;
    };
    let week = &account.windows[cap];
    if week.used_percent < 100. {
        return m;
    }
    m.waits_on = Some(cap);
    m.left = 0.;
    let Some(week_reset) = week.resets_at.filter(|at| *at > now) else {
        m.refill_at = None;
        return m;
    };
    if window.resets_at.is_none_or(|at| at <= week_reset) {
        m.refill_at = Some(week_reset);
    } else if window.used_percent < 100. {
        m.refill_at = Some(week_reset);
        m.refill_to = share(window.used_percent);
    }
    m
}

fn share_of_own_capacity_used_per_second(m: &Member, now: i64) -> Option<f64> {
    if m.waits_on.is_some() {
        return None;
    }
    let length = m.length?;
    let resets = m.resets_at.filter(|at| *at > now)?;
    let elapsed = (now - (resets - length)).to_f64_lossy();
    if elapsed < PACE_MIN_ELAPSED * length.to_f64_lossy() {
        return None;
    }
    Some((1. - share(m.used_percent)) / elapsed)
}

/// One account's part of a pool.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    /// Index of the window in the account's `windows`.
    pub window: usize,
    pub size: f64,
    pub used_percent: f64,
    /// Share of its own capacity left now, 0 to 1.
    pub left: f64,
    pub resets_at: Option<i64>,
    /// Window length in seconds, when the provider reports one.
    pub length: Option<i64>,
    /// When this account's share next comes back, and to what.
    pub refill_at: Option<i64>,
    pub refill_to: f64,
    /// Index of the spent all-model weekly window that empties this session.
    pub waits_on: Option<usize>,
    /// Share of the pool this account's next refill adds.
    pub adds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refill {
    pub at: i64,
    pub adds: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pool {
    pub key: String,
    pub id: Option<String>,
    pub period: Period,
    pub label: String,
    pub description: Option<&'static str>,
    /// Members by account index in the slice given to [`build_pools`].
    pub members: BTreeMap<usize, Member>,
    /// Every account counts as 1 because a plan size isn't published.
    pub equal: bool,
    pub capacity: f64,
    pub left: f64,
    pub next: Option<Refill>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pools {
    /// Account indices, ordered by name.
    pub order: Vec<usize>,
    pub pools: Vec<Pool>,
}

/// Groups one provider's accounts into pools, in the order their first
/// window appears, with windows by account. Accounts that reset at the same
/// moment refill together.
///
/// Codex numbers its windows by slot (primary, secondary), and a slot holds
/// a different limit on different plans, so Codex pools by period alone.
/// Other providers name the limit itself, so their ids keep pools apart.
///
/// A session window waits on the account's all-model weekly window: once
/// the week is spent, nothing in the session is usable until it resets.
/// Pace is the share of its own capacity an account uses per second, and
/// there is none while the window is too young (or untimed) to call one.
pub fn build_pools(accounts: &[&UsageLimitAccount], now: i64) -> Pools {
    let mut order: Vec<usize> = (0..accounts.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (accounts[a], accounts[b]);
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.sources.join(",").cmp(&b.sources.join(",")))
    });
    let mut pools: Vec<(Pool, Vec<(usize, usize)>)> = Vec::new();
    for &index in &order {
        let account = accounts[index];
        for (slot, window) in account.windows.iter().enumerate() {
            let p = period(window);
            let mut key = pool_key(account, window, p);
            let taken = |key: &str| {
                pools.iter().any(|(pool, entries)| {
                    pool.key == key && entries.iter().any(|(owner, _)| *owner == index)
                })
            };
            if taken(&key) {
                key.push('/');
                key.push_str(&window.name);
            }
            let position = match pools.iter().position(|(pool, _)| pool.key == key) {
                Some(position) => position,
                None => {
                    pools.push((
                        Pool {
                            key,
                            id: window.window_id.clone(),
                            period: p,
                            label: label(window, p),
                            description: None,
                            members: BTreeMap::new(),
                            equal: false,
                            capacity: 0.,
                            left: 0.,
                            next: None,
                        },
                        Vec::new(),
                    ));
                    pools.len() - 1
                }
            };
            pools[position].1.push((index, slot));
        }
    }
    let mut pools: Vec<Pool> = pools
        .into_iter()
        .map(|(mut pool, entries)| {
            pool.equal = entries
                .iter()
                .any(|(index, _)| plan_size(accounts[*index], pool.period).is_none());
            for (index, slot) in entries {
                let size = if pool.equal {
                    1.
                } else {
                    plan_size(accounts[index], pool.period).unwrap_or(1.)
                };
                pool.members
                    .insert(index, member(accounts[index], slot, pool.period, size, now));
            }
            pool.capacity = pool.members.values().map(|m| m.size).sum();
            pool.left = pool.members.values().map(|m| m.size * m.left).sum::<f64>() / pool.capacity;
            let capacity = pool.capacity;
            for m in pool.members.values_mut() {
                m.adds = match m.refill_at {
                    Some(at) if at > now && m.refill_to > m.left => {
                        m.size * (m.refill_to - m.left) / capacity
                    }
                    _ => 0.,
                };
            }
            let due = || pool.members.values().filter(|m| m.adds > 0.);
            pool.next = due().filter_map(|m| m.refill_at).min().map(|at| Refill {
                at,
                adds: due()
                    .filter(|m| m.refill_at == Some(at))
                    .map(|m| m.adds)
                    .sum(),
            });
            pool
        })
        .collect();
    pools.sort_by_key(|pool| pool.period);
    Pools { order, pools }
}

/// Where a pool stands at its next refill if the current pace holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outlook {
    /// Runs out at `at`, rounded to the quarter hour, before `refill_at`.
    RunsOut { at: i64, refill_at: i64 },
    /// About `left` (0 to 1, in five-point steps) is left at `refill_at`.
    Lasts { left: f64, refill_at: i64 },
}

/// The pool's projection to its next refill, or `None` without a pace.
pub fn outlook(pool: &Pool, now: i64) -> Option<Outlook> {
    project(
        pool.members.values(),
        pool.capacity,
        pool.left,
        pool.next.map(|next| next.at),
        now,
    )
}

fn project<'a>(
    members: impl Iterator<Item = &'a Member> + Clone,
    capacity: f64,
    left: f64,
    next: Option<i64>,
    now: i64,
) -> Option<Outlook> {
    let mut burn = 0.;
    let mut paced = false;
    for m in members.clone() {
        if let Some(rate) = share_of_own_capacity_used_per_second(m, now) {
            paced = true;
            burn += m.size * rate / capacity;
        }
    }
    if !paced {
        return None;
    }
    let refill_at = next.or_else(|| {
        members
            .filter_map(|m| m.refill_at)
            .filter(|at| *at > now)
            .min()
    })?;
    let left_at_refill = left - burn * (refill_at - now).to_f64_lossy();
    if left_at_refill <= 0. && burn > 0. {
        let empty = now.to_f64_lossy() + left / burn;
        let quarters = (empty / QUARTER_HOUR.to_f64_lossy()).round();
        return Some(Outlook::RunsOut {
            at: quarters.to_i64_saturating() * QUARTER_HOUR,
            refill_at,
        });
    }
    Some(Outlook::Lasts {
        left: (left_at_refill * 100. / 5.).round() * 5. / 100.,
        refill_at,
    })
}

/// The same projection for one account on its own, to its own refill.
pub fn account_outlook(member: &Member, now: i64) -> Option<Outlook> {
    let next = member.refill_at.filter(|_| member.adds > 0.);
    project(std::iter::once(member), member.size, member.left, next, now)
}

/// One window seen on its own, without the account's other windows: its
/// projection to its own reset.
pub fn window_outlook(window: &QuotaWindow, now: i64) -> Option<Outlook> {
    let left = share(window.used_percent);
    let member = Member {
        window: 0,
        size: 1.,
        used_percent: window.used_percent,
        left,
        resets_at: window.resets_at,
        length: window
            .duration_minutes
            .filter(|minutes| *minutes > 0)
            .map(|minutes| i64::from(minutes) * 60),
        refill_at: window.resets_at,
        refill_to: 1.,
        waits_on: None,
        adds: if window.resets_at.is_some_and(|at| at > now) {
            1. - left
        } else {
            0.
        },
    };
    account_outlook(&member, now)
}

/// The projection in words. `refill` names the horizon ("reset" or "the
/// next refill"); `clock` writes a wall-clock time.
pub fn outlook_text(outlook: &Outlook, refill: &str, clock: impl Fn(i64) -> String) -> String {
    match *outlook {
        Outlook::RunsOut { at, .. } => format!("Runs out around {}", clock(at)),
        Outlook::Lasts { left, .. } => {
            format!("About {}% left at {refill}", (left * 100.).round())
        }
    }
}

/// A measured share as a whole percentage, rounded down so a card never
/// shows more than is there.
pub fn percent(fraction: f64) -> u32 {
    (fraction * 100. + 1e-9).floor().to_u32_saturating()
}

/// Cursor's cards: its usage API reports a first-party and a third-party
/// pool and their total. Both split pools replace the total; a single pool
/// shows as included usage; otherwise every reported pool shows. Cursor's
/// docs say plans split included usage into a first-party and a third-party
/// pool, and some plans have a single pool.
pub fn cursor_cards(pools: Vec<Pool>) -> Vec<Pool> {
    const TOTAL: &str = "totalPercentUsed";
    const FIRST: &str = "autoPercentUsed";
    const THIRD: &str = "apiPercentUsed";
    const CARDS: [(&str, &str, &str); 3] = [
        (
            TOTAL,
            "Included usage",
            "Everything your plan includes this billing cycle.",
        ),
        (
            FIRST,
            "First-party models",
            "Composer, Auto and the other models Cursor lists as first-party.",
        ),
        (
            THIRD,
            "Third-party models",
            "Models from other providers, such as Claude, GPT and Gemini.",
        ),
    ];
    let find = |id: &str| pools.iter().find(|pool| pool.id.as_deref() == Some(id));
    let card = |id: &str| {
        let (_, label, description) = CARDS.iter().find(|(card, ..)| *card == id)?;
        let mut pool = find(id)?.clone();
        pool.label = (*label).into();
        pool.description = Some(description);
        Some(pool)
    };
    let (total, first, third) = (find(TOTAL), find(FIRST), find(THIRD));
    let mut shown: Vec<Pool> = if first.is_some() && third.is_some() {
        [FIRST, THIRD].into_iter().filter_map(card).collect()
    } else if total
        .is_some_and(|total| first.or(third).is_some_and(|split| same_pool(total, split)))
    {
        card(TOTAL).into_iter().collect()
    } else {
        CARDS.iter().filter_map(|(id, ..)| card(id)).collect()
    };
    shown.extend(
        pools
            .iter()
            .filter(|pool| !CARDS.iter().any(|(id, ..)| pool.id.as_deref() == Some(*id)))
            .cloned(),
    );
    shown
}

fn same_pool(a: &Pool, b: &Pool) -> bool {
    a.members.len() == b.members.len()
        && a.members.iter().all(|(account, m)| {
            b.members.get(account).is_some_and(|peer| {
                peer.used_percent.to_bits() == m.used_percent.to_bits()
                    && peer.resets_at == m.resets_at
            })
        })
}

#[cfg(test)]
mod tests;
