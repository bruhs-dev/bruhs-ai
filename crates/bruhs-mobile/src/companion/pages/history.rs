use super::*;
use bruhs_models::{
    logic::{
        context_meter::format_tokens,
        usage_dashboard::{
            cache_hit, cost_per_million, dollars, percentage, pricing_coverage, processed,
            row_cost, share,
        },
    },
    num::ToIntSaturating as _,
};
use bruhs_ui::line_chart::{
    line_chart, line_swatch, LineChartInterval, LineChartPoint, LineChartSeries, LineChartStyle,
};

fn color(provider: AgentProvider) -> Hsla {
    match provider {
        AgentProvider::Claude => theme::persimmon_500(),
        AgentProvider::Codex => theme::blueberry_400(),
        AgentProvider::Cursor => theme::rambutan_400(),
        AgentProvider::Antigravity => theme::mangosteen_400(),
        AgentProvider::Grok => theme::pandan_400(),
        AgentProvider::OpenCode => theme::durian_400(),
        AgentProvider::Acp => theme::dragonfruit_400(),
    }
}

fn row(title: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap_3()
        .text_size(scaled(theme::APP_UI_TEXT_SIZE_PX))
        .py_1()
        .child(div().flex_1().min_w_0().child(title.into()))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(value.into()))
}

fn block(title: &'static str) -> Div {
    card(CardVariant::Subtle)
        .p_3()
        .flex()
        .flex_col()
        .gap_1()
        .mt_2()
        .child(section(title, title))
}

fn chart(data: &MobileUsageHistory, cost: bool, hourly: bool) -> Div {
    let heading = match (hourly, cost) {
        (false, true) => "Daily estimated cost",
        (false, false) => "Daily processed tokens",
        (true, true) => "Hourly estimated cost",
        (true, false) => "Hourly processed tokens",
    };
    let intervals = data
        .labels
        .iter()
        .map(|text| LineChartInterval {
            axis_label: if hourly {
                text.split_whitespace()
                    .next_back()
                    .unwrap_or(text)
                    .to_owned()
            } else {
                text.clone()
            }
            .into(),
            tooltip_title: format!("{text} (UTC)").into(),
        })
        .collect();
    let series = data
        .series
        .iter()
        .map(|entry| LineChartSeries {
            label: entry.provider.label().into(),
            color: color(entry.provider),
            points: entry
                .points
                .iter()
                .map(|&(tokens, usd)| LineChartPoint {
                    value: if cost {
                        usd
                    } else {
                        Some(tokens.to_f64_lossy())
                    },
                    tooltip_value: if cost {
                        usd.map_or_else(|| "Unpriced".into(), dollars)
                    } else {
                        format_tokens(tokens)
                    }
                    .into(),
                })
                .collect(),
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .mt_3()
        .child(section("chart-heading", heading))
        .child(line_chart(
            "usage-chart",
            format!("{heading} by provider"),
            scaled(144.),
            intervals,
            series,
            LineChartStyle {
                rounded: true,
                fill_opacity: 0.11,
            },
            |v| {
                if cost {
                    dollars(v)
                } else {
                    format_tokens(v.to_u64_saturating())
                }
            },
        ))
}

impl Companion {
    pub(super) fn history_page(
        &self,
        mut pane: Div,
        data: &MobileUsageHistory,
        cx: &Context<'_, Self>,
    ) -> Div {
        let cost = self.pages.metric == Metric::Cost;
        let hourly = self.pages.applied.query.days == 0;
        let total = &data.total;
        let tokens = processed(total);
        let amount = if total.turns == 0 {
            "—".into()
        } else if cost {
            row_cost(total)
        } else {
            format_tokens(tokens)
        };
        let title = if cost {
            "Estimated API cost"
        } else {
            "Processed tokens"
        };
        let sessions = data
            .series
            .iter()
            .map(|entry| entry.sessions)
            .fold(0u64, u64::saturating_add);
        let dates = if hourly {
            "Rolling 24 hours (UTC)".to_owned()
        } else {
            data.labels
                .first()
                .zip(data.labels.last())
                .map(|(start, end)| format!("{start} to {end} (UTC)"))
                .unwrap_or_default()
        };
        let mut summary = card(CardVariant::Subtle)
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(section("usage-total", title))
            .child(
                div()
                    .id("usage-amount")
                    .role(Role::Label)
                    .aria_label(amount.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(32.))
                    .child(amount),
            )
            .child(muted(format!(
                "{} measured turns in {sessions} sessions",
                total.turns
            )))
            .child(muted(dates));
        if cost && total.turns > 0 {
            summary = summary.child(muted(pricing_coverage(total.turns, total.unpriced_turns)));
        }
        if data.partial {
            summary = summary.child(muted(
                "Some sources are unavailable. Totals may be incomplete.",
            ));
        }
        pane = pane.child(summary);
        if total.turns == 0 {
            return pane.child(muted("No measured turns in this period."));
        }
        pane = pane.child(chart(data, cost, hourly));
        for entry in &data.series {
            let value = if cost {
                row_cost(&entry.total)
            } else {
                format_tokens(processed(&entry.total))
            };
            pane = pane.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(line_swatch(color(entry.provider)))
                    .child(glyph(
                        bruhs_ui::composer::provider_logo_path(entry.provider),
                        17.,
                        theme::rambutan_300(),
                    ))
                    .child(row(entry.provider.label(), value).flex_1()),
            );
        }
        pane = pane.child(
            block("Totals")
                .child(row("Processed tokens", format_tokens(tokens)))
                .child(row(
                    "Cached input",
                    format_tokens(total.cache_read.saturating_add(total.cache_write)),
                ))
                .child(row("Uncached input", format_tokens(total.input)))
                .child(row("Output", format_tokens(total.output)))
                .child(row(
                    "Est. cache savings",
                    data.savings.map_or_else(|| "Unavailable".into(), dollars),
                ))
                .when(data.savings_partial, |el| {
                    el.child(muted("Priced cache tokens only"))
                }),
        );
        let breakdown = if cost {
            [
                data.cost.input,
                data.cost.cache_read,
                data.cost.cache_write,
                data.cost.output,
            ]
        } else {
            [
                total.input.to_f64_lossy(),
                total.cache_read.to_f64_lossy(),
                total.cache_write.to_f64_lossy(),
                total.output.to_f64_lossy(),
            ]
        };
        let sum: f64 = breakdown.iter().sum();
        if sum > 0. {
            let mut by_type = block(if cost {
                "Spend per token kind"
            } else {
                "Tokens per kind"
            });
            let mut bar = div()
                .flex()
                .w_full()
                .h(px(10.))
                .overflow_hidden()
                .rounded_full()
                .my_2();
            for ((name, tint), value) in [
                ("Input", theme::blueberry_400()),
                ("Cache read", theme::mangosteen_400()),
                ("Cache write", theme::durian_400()),
                ("Output", theme::pandan_400()),
            ]
            .into_iter()
            .zip(breakdown)
            {
                if value <= 0. {
                    continue;
                }
                bar = bar.child(
                    div()
                        .h_full()
                        .w(relative((value / sum).to_f32_lossy()))
                        .bg(tint),
                );
                let amount = if cost {
                    dollars(value)
                } else {
                    format_tokens(value.to_u64_saturating())
                };
                by_type = by_type.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(line_swatch(tint))
                        .child(row(name, amount).flex_1()),
                );
            }
            pane = pane.child(by_type.child(bar));
        }
        if cost && !data.by_speed.is_empty() {
            pane = pane.child(
                block("Spend per speed tier").children(
                    data.by_speed
                        .iter()
                        .map(|(name, usd)| row(name.clone(), dollars(*usd))),
                ),
            );
        }
        if cost && !data.cli_costs.is_empty() {
            pane =
                pane.child(block("CLI-reported cost").children(
                    data.cli_costs.iter().map(|(name, runs, usd)| {
                        row(format!("{name} ({runs} runs)"), dollars(*usd))
                    }),
                ));
        }
        let model = self.pages.breakdown == Breakdown::Model;
        let mut list = block("Breakdown").child(segmented(
            "Usage breakdown",
            ["Model", Breakdown::Day.label(hourly)],
            usize::from(!model),
            cx,
            |s, i, _, _| {
                s.pages.breakdown = if i == 0 {
                    Breakdown::Model
                } else {
                    Breakdown::Day
                };
            },
        ));
        if model {
            let mut models: Vec<_> = data.models.iter().collect();
            if cost {
                models.sort_by(|a, b| {
                    b.2.priced_subtotal()
                        .unwrap_or(-1.)
                        .total_cmp(&a.2.priced_subtotal().unwrap_or(-1.))
                });
            }
            for (provider, name, total) in models {
                let mut details = vec![
                    provider.label().to_owned(),
                    format!("{} tokens", format_tokens(processed(total))),
                ];
                if let Some(value) = share(total, &data.total, self.pages.metric) {
                    details.push(percentage(value));
                }
                list = list
                    .child(row(name.clone(), row_cost(total)))
                    .child(muted(details.join("  ")));
                let mut rates = Vec::new();
                if let Some(price) = cost_per_million(total) {
                    rates.push(format!("{} per 1M tokens", dollars(price)));
                }
                if let Some(hit) = cache_hit(total) {
                    rates.push(format!("{} cache hit", percentage(hit)));
                }
                if !rates.is_empty() {
                    list = list.child(muted(rates.join("  ")));
                }
            }
            if data.more_models {
                list = list.child(muted("More models are available on the computer."));
            }
        } else {
            for (i, label) in data.labels.iter().enumerate().rev() {
                let mut count = 0u64;
                let mut usd = Some(0.);
                for series in &data.series {
                    let (tokens, price) = series.points[i];
                    count = count.saturating_add(tokens);
                    usd = usd.zip(price).map(|(a, b)| a + b);
                }
                list = list.child(row(
                    label.clone(),
                    if cost {
                        usd.map_or_else(|| "Unpriced".into(), dollars)
                    } else {
                        format_tokens(count)
                    },
                ));
            }
        }
        pane.child(list)
    }
}
