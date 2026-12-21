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
    ) -> Self {
        let total = summary(&data.report);
        let ranked = ranked_models(&data.report, metric);
        let peak = ranked.first().map(|r| r.total);
        let mut items = Vec::new();
        let mut keys = Vec::new();
        let mut entries = BTreeMap::new();
        for (index, r) in ranked.into_iter().enumerate() {
            *next += 1;
            keys.push((*next, r.key()));
            let fraction = share(r.total, &total, metric).map_or_else(|| "—".into(), percentage);
            let cost = row_cost(r.total);
            let tokens = processed(r.total);
            items.push(
                Item::new(*next, r.model)
                    .detail(format!(
                        "{} · {} turns · {cost} · {tokens} tokens",
                        r.provider.label(),
                        r.total.turns
                    ))
                    .trailing(fraction.clone()),
            );
            entries.insert(
                *next,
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
    let prices = &data.report.breakdown.cost_by_type;
    let series = if cost {
        [
            prices.input,
            prices.cache_read,
            prices.cache_write,
            prices.output,
        ]
    } else {
        [
            total.input,
            total.cache_read,
            total.cache_write,
            total.output,
        ]
        .map(|v| v.to_f64_lossy())
    };
    let sum = series.iter().sum::<f64>();
    if sum > 0. && sum.is_finite() {
        let mut bars = Vec::new();
        let mut labels = Vec::new();
        let groups = [
            ("usage-legend-input", "Input", 0x599adc),
            ("usage-legend-read", "Cache read", 0xa981c9),
            ("usage-legend-write", "Cache write", 0xdda840),
            ("usage-legend-output", "Output", 0x66af4b),
        ];
        let mut end = 0.;
        let mut start = 0;
        for ((key, title, color), n) in groups.into_iter().zip(series) {
            let color = Rgb::from_hex(color);
            end += n.max(0.) / sum * f64::from(width);
            let edge = end.round().to_u16_saturating().min(width);
            if edge > start {
                bars.push(spacer().width(edge - start).background(color));
            }
            start = edge;
            let amount = if cost {
                dollars(n)
            } else {
                format_tokens(n.to_u64_saturating())
            };
            labels.push(
                row([
                    spacer().width(14).height(3).background(color),
                    text(key, format!("{title} {amount}"), theme.secondary),
                ])
                .center_items(),
            );
        }
        parts.push(
            text(
                "usage-types",
                if cost {
                    "Cost by type"
                } else {
                    "Tokens by type"
                },
                theme.body,
            )
            .height(22),
        );
        parts.push(row(bars).height(6).gap(0));
        parts.push(row(labels).height(22));
    }
    column(parts).gap(6)
}
