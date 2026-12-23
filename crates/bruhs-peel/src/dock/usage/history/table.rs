use super::*;
use crate::usage_plot::Colors;
use bruhs_models::{
    logic::context_meter::format_tokens,
    num::{ToFloatLossy, ToIntSaturating},
};
use peel::{Rgb, TextStyle};
use std::collections::BTreeMap;

pub(super) const LIST: Key = "usage-ranked-models";

#[derive(Default)]
pub(super) struct Table {
    pub(super) keys: Vec<(u64, ModelKey)>,
    rows: Rows,
    time: Option<TextSnapshot>,
}

struct Row {
    number: usize,
    provider: AgentProvider,
    cost: String,
    tokens: String,
    share: String,
    bar: u8,
}

fn text<A>(key: Key, value: impl Into<String>, style: TextStyle) -> View<A> {
    label(key, value.into()).control_style(ControlStyle {
        text: style,
        ..Default::default()
    })
}

impl Table {
    pub(super) fn new(
        data: &UsageDashboardReport,
        metric: Metric,
        period: Period,
        next: &mut u64,
        previous: Option<&Self>,
    ) -> Self {
        let total = summary(&data.report);
        let ranked = ranked_models(&data.report, metric);
        let peak = ranked.first().map(|r| r.total);
        let mut items = Vec::new();
        let mut keys = Vec::new();
        let known: std::collections::HashMap<_, _> = previous
            .into_iter()
            .flat_map(|t| &t.keys)
            .map(|(id, k)| ((k.provider, k.model.as_str()), *id))
            .collect();
        let mut entries = BTreeMap::new();
        for (index, r) in ranked.into_iter().enumerate() {
            let id = known
                .get(&(r.provider, r.model))
                .copied()
                .unwrap_or_else(|| {
                    *next += 1;
                    *next
                });
            keys.push((id, r.key()));
            let fraction = share(r.total, &total, metric).map_or_else(|| "—".into(), percentage);
            let cost = row_cost(r.total);
            let tokens = processed(r.total);
            items.push(
                Item::new(id, r.model)
                    .detail(format!(
                        "{} · {} turns · {cost} · {tokens} tokens",
                        r.provider.label(),
                        r.total.turns
                    ))
                    .trailing(fraction.clone()),
            );
            entries.insert(
                id,
                Row {
                    number: index + 1,
                    provider: r.provider,
                    cost,
                    tokens: format_tokens(tokens),
                    share: fraction,
                    bar: peak
                        .and_then(|peak| share(r.total, peak, metric))
                        .map_or(0, |value| (100. * value).round().to_u8_saturating()),
                },
            );
        }
        let rows = Rows::new(items)
            .expect("ranked models")
            .with_cells(61, move |item, theme| {
                let data = &entries[&item.id];
                let colors = Colors {
                    theme,
                    accent: Rgb::from_hex(appearance::prose().palette.accent[4]),
                    muted: theme.secondary,
                };
                let line = row([
                    text("rank", data.number.to_string(), theme.secondary).width(38),
                    column([
                        text(
                            "model",
                            format!("{}  ·  {}", item.label, data.provider.label()),
                            theme.body,
                        )
                        .height(25),
                        spacer()
                            .height(6)
                            .background(appearance::overlay(
                                theme.window,
                                theme.body.foreground.unwrap_or(theme.selection),
                                9,
                            ))
                            .meter_fill(colors.tint(data.provider), data.bar),
                    ])
                    .gap(5)
                    .height(36),
                    text("cost", data.cost.clone(), theme.body).width(117),
                    text("share", data.share.clone(), theme.secondary).width(86),
                    text("tokens", data.tokens.clone(), theme.body).width(92),
                ])
                .gap(13)
                .center_items();
                column([line, spacer().height(1).background(theme.surface)])
                    .gap(0)
                    .padding_xy(8, 0)
            });
        Self {
            rows,
            keys,
            time: Some(time_report(data, metric, period)),
        }
    }
    pub(super) fn view(&self, kind: Breakdown, hourly: bool) -> View<Action> {
        let theme = appearance::theme();
        let choice =
            |key, by: Breakdown| tab(key, by.label(hourly), send(Change::By(by)), by == kind);
        let title = row([
            text("usage-table-heading", "Breakdown", theme.body),
            choice("usage-by-model", Breakdown::Model).width(78),
            choice("usage-by-time", Breakdown::Day).width(70),
        ])
        .height(33)
        .center_items();
        if kind == Breakdown::Day {
            return column([
                title,
                document(
                    "usage-time-report",
                    "Usage by date and provider",
                    self.time.clone().expect("time report"),
                )
                .height(260),
            ])
            .gap(8);
        }
        let headings = row([
            text("usage-rank-title", "#", theme.secondary).width(38),
            text("usage-name-title", "Model", theme.secondary),
            text("usage-cost-title", "Cost", theme.secondary).width(117),
            text("usage-share-title", "Share", theme.secondary).width(86),
            text("usage-tokens-title", "Tokens", theme.secondary).width(92),
        ])
        .padding_xy(8, 0)
        .gap(13)
        .height(23);
        let count = u16::try_from(self.keys.len().clamp(1, 8)).expect("bounded rows");
        column([
            title,
            headings,
            list_box(LIST, "Usage by model", self.rows.clone(), |id| {
                send(Change::Ranked(id))
            })
            .without_default_selection()
            .height(61 * count + 2),
        ])
        .gap(6)
    }
}

fn time_report(data: &UsageDashboardReport, metric: Metric, period: Period) -> TextSnapshot {
    let mut text = TextBuffer::default();
    let history = &data.report;
    let mut line =
        |label: String, total: &UsageTotal, providers: Option<&BTreeMap<String, UsageTotal>>| {
            text.push_styled(
                &format!(
                    "{label}    {} tokens    {}\n",
                    processed(total),
                    row_cost(total)
                ),
                appearance::theme().body,
            );
            if let Some(entries) = providers {
                for provider in AgentProvider::ALL {
                    if let Some(value) = entries.get(provider.as_str()) {
                        text.push(&format!(
                            "{}  {}     ",
                            provider.label(),
                            amount(value, metric)
                        ));
                    }
                }
                text.push("\n");
            }
            text.push("\n");
        };
    if period == Period::Last24h {
        for (hour, total) in history.by_hour.iter().rev() {
            if let Some(time) = hour
                .checked_mul(1000)
                .and_then(|ms| bruhs_ui::calendar::wall_clock_from_instant(ms, |_| 0))
            {
                line(
                    time.format("%b %-d %H:%M UTC").to_string(),
                    total,
                    history.breakdown.by_hour_provider.get(hour),
                );
            }
        }
        if history.by_hour.is_empty() {
            text.push("No hourly activity reported.");
        }
    } else {
        for (day, total) in history.by_day.iter().rev() {
            line(
                day.clone(),
                total,
                history.breakdown.by_day_provider.get(day),
            );
        }
        if history.by_day.is_empty() {
            text.push("No daily activity reported.");
        }
    }
    text.snapshot().start_at_top(true)
}

pub(super) fn totals(
    total: &UsageTotal,
    data: &UsageDashboardReport,
    width: u16,
    cost: bool,
) -> View<Action> {
    let theme = appearance::theme();
    let pair = |key, title, value_key, value| {
        column([
            text(key, title, theme.secondary).height(21),
            text(value_key, value, theme.body).height(25),
        ])
        .gap(0)
    };
    let cached = total.cache_read.saturating_add(total.cache_write);
    let savings = &data.report.breakdown.cache_savings;
    let saved = if cached == 0 {
        dollars(0.)
    } else if savings.priced_tokens == 0 {
        "Unavailable".to_owned()
    } else if savings.priced_tokens < cached {
        format!("{} (partial)", dollars(savings.estimated_usd))
    } else {
        dollars(savings.estimated_usd)
    };
    let totals = row([
        pair(
            "processed-name",
            "Processed tokens",
            "processed-value",
            format_tokens(processed(total)),
        ),
        pair(
            "cached-name",
            "Cached input",
            "cached-value",
            format_tokens(cached),
        ),
        pair(
            "uncached-name",
            "Uncached input",
            "uncached-value",
            format_tokens(total.input),
        ),
        pair(
            "output-name",
            "Output",
            "output-value",
            format_tokens(total.output),
        ),
        pair("savings-name", "Est. cache savings", "savings-value", saved),
    ])
    .height(46);
    let mut parts = vec![
        spacer().height(1).background(theme.surface),
        text("usage-totals", "Totals", theme.body).height(22),
        totals,
    ];
    if cost {
        let bill = &data.report.breakdown;
        let span = width.saturating_sub(24) / 2;
        let mut left = vec![text("usage-types", "Cost by type", theme.body).height(22)];
        let mut right = vec![text("usage-speed", "Cost by speed", theme.body).height(22)];
        let prices = type_lines(&bill.cost_by_type);
        let speed = speed_lines(&bill.cost_by_speed);
        distribution(&mut left, &prices, span, true, "usage-empty-types");
        distribution(&mut right, &speed, span, true, "usage-empty-speed");
        for (key, value) in fast_details(&bill.fast_pricing) {
            right.push(text(key, value, theme.secondary).height(21));
        }
        let left = column(left).gap(6);
        let right = column(right).gap(6);
        let h = left
            .natural_height()
            .max(right.natural_height())
            .to_u16_saturating();
        let panel = |v: View<Action>| {
            let height = v.natural_height().to_u16_saturating();
            column([v.height(height), spacer()]).gap(0)
        };
        parts.push(row([panel(left), panel(right)]).gap(24).height(h));
        if !bill.cli_costs.is_empty() {
            parts.push(text("usage-cli", "CLI-reported cost", theme.body).height(24));
            parts.push(text("usage-cli-note", BILLING, theme.secondary).height(22));
            for (key, value) in cli_reports(bill) {
                parts.push(text(key, value, theme.body).height(22));
            }
        }
    } else {
        let values = [
            total.input,
            total.cache_read,
            total.cache_write,
            total.output,
        ];
        let entries = [
            ("usage-legend-input", "Input", 0x599adc),
            ("usage-legend-read", "Cache read", 0xa981c9),
            ("usage-legend-write", "Cache write", 0xdda840),
            ("usage-legend-output", "Output", 0x66af4b),
        ]
        .into_iter()
        .zip(values)
        .map(|((k, label, color), n)| (k, label, color, n.to_f64_lossy()))
        .collect::<Vec<_>>();
        parts.push(text("usage-types", "Tokens by type", theme.body).height(22));
        distribution(&mut parts, &entries, width, false, "usage-empty-types");
    }
    if data.imported_records != 0 {
        parts.push(text("usage-imports", imports(data), theme.secondary).height(22));
    }
    column(parts).gap(6)
}

use bruhs_models::agent_extensions::{
    FastPricing, UsageEstimate, UsageHistoryBreakdown, UsageSpeed,
};
const BILLING: &str = "API-equivalent amounts. Subscription billing is separate.";
type Slice = (Key, &'static str, u32, f64);
fn type_lines(prices: &UsageEstimate) -> [Slice; 4] {
    [
        ("usage-legend-input", "Input", 0x599adc, prices.input),
        ("usage-legend-output", "Output", 0x66af4b, prices.output),
        (
            "usage-legend-read",
            "Cache reads",
            0xa981c9,
            prices.cache_read,
        ),
        (
            "usage-legend-write",
            "Cache writes",
            0xdda840,
            prices.cache_write,
        ),
    ]
}
fn speed_lines(speed: &BTreeMap<UsageSpeed, f64>) -> Vec<Slice> {
    [
        (UsageSpeed::Standard, "usage-standard", "Standard", 0x599adc),
        (UsageSpeed::Fast, "usage-fast", "Fast", 0x66af4b),
        (UsageSpeed::Unknown, "usage-unknown", "Unknown", 0xdd675a),
    ]
    .into_iter()
    .filter_map(|(kind, key, label, color)| Some((key, label, color, *speed.get(&kind)?)))
    .collect()
}
fn imports(data: &UsageDashboardReport) -> String {
    format!(
        "{} CLI history records are tracked separately.",
        data.imported_records
    )
}
fn cli_reports(bill: &UsageHistoryBreakdown) -> impl Iterator<Item = (Key, String)> + '_ {
    AgentProvider::ALL.into_iter().filter_map(|provider| {
        let row = bill.cli_costs.get(provider.as_str())?;
        let key = match provider {
            AgentProvider::Claude => "usage-cli-claude",
            AgentProvider::Codex => "usage-cli-codex",
            AgentProvider::Cursor => "usage-cli-cursor",
            AgentProvider::Antigravity => "usage-cli-antigravity",
            AgentProvider::Grok => "usage-cli-grok",
            AgentProvider::OpenCode => "usage-cli-opencode",
            AgentProvider::Acp => "usage-cli-acp",
        };
        let unit = if row.runs == 1 { "run" } else { "runs" };
        Some((
            key,
            format!(
                "{}    {} {unit}    {}",
                provider.label(),
                row.runs,
                dollars(row.usd)
            ),
        ))
    })
}
fn fast_details(fast: &FastPricing) -> Vec<(Key, String)> {
    let mut notes = Vec::new();
    let turns = |n| format!("{n} fast {}", if n == 1 { "turn" } else { "turns" });
    if fast.tier_priced_turns > 0 {
        notes.push((
            "usage-premium",
            format!("Est. fast premium {}", dollars(fast.premium_usd)),
        ));
    }
    if fast.standard_fallback_turns > 0 {
        notes.push((
            "usage-fallback",
            format!(
                "Standard rates used for {}",
                turns(fast.standard_fallback_turns)
            ),
        ));
    }
    if fast.unpriced_turns > 0 {
        notes.push((
            "usage-unpriced",
            format!("{} unpriced", turns(fast.unpriced_turns)),
        ));
    }
    if fast.includes_legacy_report {
        notes.push((
            "usage-legacy",
            "Some linked reports lack fast pricing details.".into(),
        ));
    }
    notes
}

fn distribution(
    parts: &mut Vec<View<Action>>,
    entries: &[Slice],
    width: u16,
    cost: bool,
    key: Key,
) {
    let theme = appearance::theme();
    let mut bars = Vec::new();
    let mut labels = Vec::new();
    let mut end = 0.;
    let mut start = 0;
    let valid = entries.iter().filter(|e| e.3 > 0. && e.3.is_finite());
    let sum = valid.clone().map(|e| e.3).sum::<f64>();
    if sum == 0. || !sum.is_finite() {
        let msg = if cost {
            "No priced usage in this period."
        } else {
            "No tokens in this period."
        };
        parts.push(text(key, msg, theme.secondary).height(23));
        return;
    }
    let per_row = usize::from((width / 185).max(1));
    for &(key, title, color, n) in valid {
        let color = Rgb::from_hex(color);
        end += n / sum * f64::from(width);
        let edge = end.round().to_u16_saturating().min(width);
        if edge > start {
            bars.push(spacer().width(edge - start).background(color));
        }
        start = edge;
        let value = if cost {
            dollars(n)
        } else {
            format_tokens(n.to_u64_saturating())
        };
        labels.push(
            row([
                spacer().width(14).height(3).background(color),
                text(key, format!("{title} {value}"), theme.secondary),
            ])
            .center_items(),
        );
    }
    parts.push(row(bars).height(6).gap(0));
    while !labels.is_empty() {
        parts.push(row(labels.drain(..per_row.min(labels.len()))).height(22));
    }
}

pub(super) fn cost_text(
    text: &mut TextBuffer,
    prices: &UsageEstimate,
    speed: &BTreeMap<UsageSpeed, f64>,
    fast: &FastPricing,
) {
    let rates = speed_lines(speed);
    for (title, entries) in [
        ("Cost by type", &type_lines(prices)[..]),
        ("Cost by speed", &rates[..]),
    ] {
        let labels = entries
            .iter()
            .filter(|e| e.3.is_finite() && e.3 > 0.)
            .map(|(_, label, _, v)| format!("{label} {}", dollars(*v)))
            .collect::<Vec<_>>();
        text.push(&format!("\n\n{title}\n"));
        if labels.is_empty() {
            text.push("No priced usage in this period.");
        } else {
            text.push(&labels.join("    "));
        }
    }
    for (_, line) in fast_details(fast) {
        text.push(&format!("\n{line}"));
    }
}

pub(super) fn report(text: &mut TextBuffer, data: &UsageDashboardReport, cost: bool) {
    let bill = &data.report.breakdown;
    if cost {
        cost_text(
            text,
            &bill.cost_by_type,
            &bill.cost_by_speed,
            &bill.fast_pricing,
        );
        if !bill.cli_costs.is_empty() {
            text.push(&format!("\n\nCLI-reported cost\n{BILLING}"));
            for (_, line) in cli_reports(bill) {
                text.push(&format!("\n{line}"));
            }
        }
    }
    if data.imported_records != 0 {
        text.push(&format!("\n\n{}", imports(data)));
    }
}
