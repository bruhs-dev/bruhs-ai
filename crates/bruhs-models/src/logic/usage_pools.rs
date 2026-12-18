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
mod tests {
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
        let length =
            |provider: &str, name: &str, minutes: Option<u32>, id: Option<&'static str>| {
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
}
