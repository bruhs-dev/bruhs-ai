use super::*;
use bruhs_models::{
    agent_extensions::quota_countdown,
    logic::{
        usage_dashboard::reading_age,
        usage_pools::{self as pools, percent},
    },
};
use peel::Rgb;
use std::collections::BTreeMap;

pub(super) enum Target {
    Account(usize),
    Link(String),
}

#[derive(Default)]
pub(super) struct Cards {
    rows: Rows,
    pub(super) dashboard: wide::Dashboard,
    pub(super) targets: BTreeMap<u64, Target>,
    descriptions: BTreeMap<u64, String>,
    pub(super) status: Option<String>,
}
impl Cards {
    pub(super) fn rows(&self) -> Rows {
        self.rows.clone()
    }
    pub(super) fn describe(&self, id: u64) -> &str {
        self.descriptions.get(&id).map_or("", String::as_str)
    }
}
fn draw(item: &Item, theme: peel::Theme, remaining: Option<u16>) -> View<()> {
    let mut body = vec![
        label("limit-name", item.label.as_ref())
            .height(22)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    size: theme.body.size,
                    ..theme.heading
                },
                ..Default::default()
            }),
        label("limit-note", item.detail.as_deref().unwrap_or_default())
            .height(22)
            .control_style(ControlStyle {
                text: theme.secondary,
                ..Default::default()
            }),
    ];
    if let Some(left) = remaining {
        let tint = match (left <= 10, theme.dark) {
            (true, true) => 0xf8a09c,
            (true, false) => 0x972631,
            (false, true) => 0x7fcc6e,
            (false, false) => 0x235820,
        };
        let track = row([
            spacer()
                .width(2 * left)
                .background(Rgb::from_hex(tint))
                .corner_radius(4),
            spacer(),
        ])
        .gap(0)
        .width(200)
        .height(8)
        .background(appearance::overlay(
            theme.surface,
            theme.body.foreground.unwrap_or(theme.selection),
            18,
        ))
        .corner_radius(4);
        body.push(
            row([
                track,
                label("limit-left", item.trailing.as_deref().unwrap_or_default()),
            ])
            .height(21)
            .gap(12)
            .center_items(),
        );
    }
    column(body)
        .padding(8)
        .gap(2)
        .background(appearance::overlay(
            theme.surface,
            theme.body.foreground.unwrap_or(theme.selection),
            5,
        ))
        .corner_radius(9)
}
pub(super) fn build(report: &UsageLimitSnapshot, now: i64, id: &mut u64) -> Cards {
    let mut out = Cards::default();
    let mut rows = Vec::new();
    let mut bars = BTreeMap::new();
    let mut providers = BTreeMap::new();
    let order = [
        "Codex",
        "Claude",
        "Grok",
        "OpenCode",
        "Antigravity",
        "Cursor",
    ];
    for (index, account) in report.accounts.iter().enumerate() {
        let rank = order
            .iter()
            .position(|&p| p == account.provider)
            .unwrap_or(order.len());
        providers
            .entry((rank, account.provider.as_str()))
            .or_insert_with(Vec::new)
            .push((index, account));
    }
    let age = report
        .accounts
        .iter()
        .flat_map(|a| &a.windows)
        .map(|w| w.observed_at)
        .filter(|&t| t > 0)
        .min()
        .and_then(|at| reading_age(at, now));
    out.status = age.map(|value| format!("Oldest quota reading {value}"));
    for ((_, provider), group) in providers {
        let accounts: Vec<_> = group.iter().map(|&(_, a)| a).collect();
        let mut built = pools::build_pools(&accounts, now);
        if provider == "Cursor" {
            built.pools = pools::cursor_cards(built.pools);
        }
        let mut seen = vec![false; group.len()];
        for pool in &built.pools {
            let title = if pool.label.is_empty() {
                pool.period.label()
            } else {
                &pool.label
            };
            let pooled = pool.members.len() > 1;
            let left = percent(pool.left);
            let mut description = String::new();
            if let Some(text) = pool.description {
                description.push_str(&format!("\n{text}"));
            }
            if let Some(outlook) = pools::outlook(pool, now) {
                let forecast = pools::outlook_text(
                    &outlook,
                    if pooled { "the next refill" } else { "reset" },
                    |at| quota_countdown(at, now),
                );
                description.push_str(&format!("\n{forecast}"));
            }
            if pooled {
                if let Some(next) = pool.next {
                    description.push_str(&format!(
                        "\n{}% comes back {}",
                        percent(next.adds),
                        quota_countdown(next.at, now)
                    ));
                }
                if pool.equal {
                    description
                        .push_str("\nAccounts count equally because plan sizes aren’t published.");
                }
            }
            let mut card = wide::Pool {
                provider: provider.to_owned(),
                title: title.to_owned(),
                total: format!("{left}% left"),
                summary: description.trim_start().to_owned(),
                members: Vec::new(),
            };
            let description = format!("\n\n{title} · {left}% left{description}");
            for &position in &built.order {
                let Some(member) = pool.members.get(&position) else {
                    continue;
                };
                let (index, account) = group[position];
                seen[position] = true;
                *id += 1;
                let account_left = percent(member.left).min(100);
                let reset = member.resets_at.map_or_else(
                    || "No reset time".into(),
                    |at| format!("Resets {}", quota_countdown(at, now)),
                );
                card.members.push(wide::Segment {
                    id: *id,
                    name: short_name(account).to_owned(),
                    left: u8::try_from(account_left).unwrap_or(100),
                    reset: reset.clone(),
                    credits: account.credits,
                });
                let mut details = description.clone();
                if pooled {
                    details.push_str(&format!("\nThis account · {account_left}% left"));
                }
                details.push_str(&format!("\n{reset}"));
                if let Some(outlook) = pools::account_outlook(member, now).filter(|_| pooled) {
                    details.push_str(&format!(
                        "\n{}",
                        pools::outlook_text(&outlook, "reset", |at| quota_countdown(at, now))
                    ));
                }
                let name = if pooled {
                    format!("{provider} · {title} · {left}% left in pool")
                } else {
                    format!("{provider} · {title}")
                };
                rows.push(
                    Item::new(*id, name)
                        .detail(format!("{} · {reset}", short_name(account)))
                        .trailing(format!("{account_left}% left")),
                );
                bars.insert(*id, u16::try_from(account_left).unwrap_or(100));
                out.targets.insert(*id, Target::Account(index));
                out.descriptions.insert(*id, details);
            }
            out.dashboard.pools.push(card);
        }
        for ((index, account), shown) in group.into_iter().zip(seen) {
            if !shown {
                *id += 1;
                rows.push(
                    Item::new(*id, format!("{provider} · {}", short_name(account))).detail(
                        if account.zero_spend_cap {
                            "$0 cap"
                        } else {
                            "No active windows"
                        },
                    ),
                );
                out.targets.insert(*id, Target::Account(index));
            }
        }
    }
    for page in &report.external {
        let Ok(url) = url::Url::parse(&page.url) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            continue;
        }
        *id += 1;
        rows.push(
            Item::new(*id, format!("{} · Manage usage ↗", page.label))
                .detail(page.sources.join(", ")),
        );
        out.dashboard
            .pages
            .push((*id, page.label.clone(), page.sources.join(", ")));
        out.targets.insert(*id, Target::Link(url.to_string()));
    }
    for notice in &report.notices {
        *id += 1;
        rows.push(Item::new(*id, notice.as_str()));
    }
    if rows.is_empty() {
        out.status = Some("No providers reported subscription limits.".into());
    }
    out.rows = Rows::new(rows)
        .expect("distinct limit cards")
        .with_cells(88, move |item, theme| {
            draw(item, theme, bars.get(&item.id).copied())
        });
    out
}
