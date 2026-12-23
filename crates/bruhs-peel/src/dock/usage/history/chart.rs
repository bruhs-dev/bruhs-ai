use super::*;
use crate::usage_plot::{self as plot, Colors};
use bruhs_models::{
    logic::{context_meter::format_tokens, usage_dashboard::rollup},
    mobile::{MobileUsageHistory, MobileUsageSeries},
    num::{ToFloatLossy, ToIntSaturating},
};
use peel::{drawing, DrawEvent, Drawing, Rgb, TextStyle};
use std::cell::{Cell, RefCell};

#[derive(PartialEq, Eq)]
struct Keyframe {
    colors: Colors,
    width: u16,
    selected: Option<usize>,
    cost: bool,
}

#[derive(Default)]
pub(super) struct Chart {
    data: MobileUsageHistory,
    loaded: i64,
    api_cost: Option<f64>,
    selected: Option<usize>,
    width: Cell<u16>,
    cache: RefCell<Option<(Keyframe, Drawing)>>,
}

const HEIGHT: u16 = 182;
fn input(event: DrawEvent) -> Option<Action> {
    let change = match event {
        DrawEvent::Press { x, pan: false, .. } if x.is_finite() => Change::Point(x),
        DrawEvent::Key {
            key,
            primary: false,
            shift: false,
        } if matches!(key.as_str(), "left" | "right") => Change::Step(key == "right"),
        _ => return None,
    };
    Some(send(change))
}
fn styled(key: Key, title: impl Into<String>, text: TextStyle) -> View<Action> {
    label(key, title.into()).control_style(ControlStyle {
        text,
        ..Default::default()
    })
}
impl Chart {
    pub(super) fn visible(&self) -> bool {
        !self.data.series.is_empty()
    }
    pub(super) fn refresh(&mut self, report: &UsageDashboardReport, period: Period) {
        let mut next = Self::new(report, period);
        if let Some(label) = self.selected.and_then(|i| self.data.labels.get(i)) {
            next.selected = next.data.labels.iter().position(|item| item == label);
        }
        *self = next;
    }
    pub(super) fn new(report: &UsageDashboardReport, period: Period) -> Self {
        let breakdown = &report.report.breakdown;
        let mut chart = Self {
            loaded: crate::EpochMs::now().as_millis() / 1000,
            api_cost: (!breakdown.cost_by_speed.is_empty()).then(|| breakdown.cost_by_type.total()),
            ..Default::default()
        };
        let mut rows = Vec::new();
        let clock = |seconds: i64| {
            bruhs_ui::calendar::wall_clock_from_instant(seconds.checked_mul(1000)?, |_| 0)
        };
        match period {
            Period::Last24h => {
                let Some(end) = report.last_24h_ending_at else {
                    return chart;
                };
                let start = end
                    .saturating_sub(86400)
                    .div_euclid(3600)
                    .saturating_mul(3600);
                for hour in (start..end).step_by(3600).take(25) {
                    if let Some(time) = clock(hour) {
                        chart
                            .data
                            .labels
                            .push(time.format("%b %-d %H:%M").to_string());
                        rows.push(breakdown.by_hour_provider.get(&hour));
                    }
                }
            }
            Period::Days(days) => {
                let Some(now) = clock(crate::EpochMs::now().as_millis() / 1000) else {
                    return chart;
                };
                for offset in (0..u64::from(days.min(90))).rev() {
                    if let Some(day) = now.date().checked_sub_days(offset) {
                        chart.data.labels.push(day.format("%b %-d").to_string());
                        rows.push(breakdown.by_day_provider.get(&day.to_string()));
                    }
                }
            }
        }
        for provider in AgentProvider::ALL {
            let name = provider.as_str();
            let mut values = rows.iter().map(|row| row.and_then(|map| map.get(name)));
            let total = rollup(values.clone().flatten());
            if total.turns == 0 {
                continue;
            }
            let points = values
                .by_ref()
                .map(|value| {
                    value.map_or((0, Some(0.)), |total| {
                        (processed(total), total.estimated_usd)
                    })
                })
                .collect();
            chart.data.series.push(MobileUsageSeries {
                provider,
                total,
                points,
                sessions: breakdown
                    .sessions_by_provider
                    .get(name)
                    .copied()
                    .unwrap_or_default(),
            });
        }
        chart.data.total = summary(&report.report);
        chart
    }
    pub(super) fn select(&mut self, event: Change, cost: bool, cx: &mut Context<Action>) {
        let count = self.data.labels.len();
        let width = f64::from(self.width.get());
        if count == 0 || width < 1. {
            return;
        }
        let next = match event {
            Change::Point(x) if (0. ..=width).contains(&x) => {
                let slot = (x / width * count.to_f64_lossy())
                    .floor()
                    .to_usize_saturating()
                    .min(count - 1);
                (self.selected != Some(slot)).then_some(slot)
            }
            Change::Step(true) => Some(self.selected.map_or(0, |i| (i + 1).min(count - 1))),
            Change::Step(false) => Some(self.selected.map_or(count - 1, |i| i.saturating_sub(1))),
            _ => return,
        };
        if next != self.selected {
            self.selected = next;
            if let Some(index) = next {
                cx.announce(&plot::point_text(&self.data, index, cost));
            }
        }
    }
    fn plot(&self, colors: Colors, width: u16, cost: bool, hourly: bool) -> View<Action> {
        let maximum = self
            .data
            .series
            .iter()
            .flat_map(|entry| &entry.points)
            .filter_map(|p| plot::value(p, cost))
            .fold(0., f64::max);
        let value = |n: f64| {
            if cost {
                dollars(n)
            } else {
                format_tokens(n.to_u64_saturating())
            }
        };
        let tick = |key, text: String| {
            styled(
                key,
                text,
                TextStyle {
                    size: 12,
                    ..colors.muted
                },
            )
            .height(19)
        };
        let y = column([
            tick("usage-chart-top", value(maximum)),
            spacer(),
            tick("usage-chart-mid", value(maximum / 2.)),
            spacer(),
            tick("usage-chart-base", value(0.)),
        ])
        .gap(0)
        .width(57);
        let width = width.saturating_sub(65).max(1);
        self.width.set(width);
        let state = Keyframe {
            colors,
            width,
            selected: self.selected,
            cost,
        };
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_none_or(|(key, _)| *key != state) {
            let path = plot::series_paths(
                &colors,
                &self.data,
                cost,
                maximum,
                (width, HEIGHT),
                self.selected,
            );
            *cache = Some((state, path));
        }
        let title = if cost {
            "Estimated cost by provider"
        } else {
            "Processed tokens by provider"
        };
        let interval = self.selected.map_or_else(
            || "Use the arrow keys or select a point to inspect usage.".into(),
            |i| plot::point_text(&self.data, i, cost),
        );
        let canvas = drawing(
            "usage-chart",
            title,
            cache.as_ref().expect("chart").1.clone(),
            input,
        )
        .adjustable_drawing(interval.clone());
        let axis = |i: usize| {
            let label = &self.data.labels[i];
            if hourly {
                label
                    .split_whitespace()
                    .next_back()
                    .unwrap_or(label)
                    .to_owned()
            } else {
                label.clone()
            }
        };
        let count = self.data.labels.len();
        let gap = cost && self.data.total.unpriced_turns > 0;
        let caption = if self.selected.is_some() {
            interval
        } else if gap {
            "Gaps indicate missing model prices.".into()
        } else {
            String::new()
        };
        let height = if caption.is_empty() {
            1
        } else {
            appearance::wrapped_lines(&caption, f64::from(width) + 65., 9.).max(1) * 21
        };
        column([
            styled(
                "usage-chart-title",
                match (hourly, cost) {
                    (true, true) => "Hourly estimated cost",
                    (false, true) => "Daily estimated cost",
                    (true, false) => "Hourly processed tokens",
                    (false, false) => "Daily processed tokens",
                },
                colors.theme.body,
            )
            .height(22),
            row([y, canvas]).gap(8).height(HEIGHT),
            row([
                spacer().width(65),
                tick("usage-axis-first", axis(0)).width(63),
                spacer(),
                tick("usage-axis-mid", axis(count / 2)).width(63),
                spacer(),
                tick("usage-axis-last", axis(count - 1)).width(63),
            ])
            .gap(0)
            .height(20),
            label("usage-interval", caption)
                .control_style(ControlStyle {
                    text: colors.muted,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(height),
        ])
        .gap(4)
    }
    fn summary(&self, colors: Colors, cost: bool) -> View<Action> {
        let total = &self.data.total;
        let theme = colors.theme;
        let amount = |total: &UsageTotal| {
            if cost {
                row_cost(total)
            } else {
                format_tokens(processed(total))
            }
        };
        let activity = |turns: u64, sessions: u64, detail: bool| {
            let (n, unit) = match (sessions, detail) {
                (0, true) => (turns, "measured turn"),
                (0, false) => (turns, "turn"),
                (_, true) => (sessions, "recorded session"),
                (_, false) => (sessions, "session"),
            };
            format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
        };
        let sessions = self
            .data
            .series
            .iter()
            .map(|e| e.sessions)
            .fold(0, u64::saturating_add);
        let mut items = vec![
            styled(
                "usage-figure-name",
                if cost {
                    "Estimated API cost"
                } else {
                    "Processed tokens"
                },
                colors.muted,
            )
            .height(22),
            styled(
                "usage-figure",
                if cost {
                    self.api_cost.map_or_else(|| "Unpriced".into(), dollars)
                } else {
                    amount(total)
                },
                TextStyle {
                    size: 29,
                    ..theme.heading
                },
            )
            .height(42),
            styled(
                "usage-turns",
                activity(total.turns, sessions, true),
                colors.muted,
            )
            .height(22),
        ];
        if cost {
            items.push(
                styled(
                    "usage-coverage",
                    pricing_coverage(total.turns, total.unpriced_turns),
                    colors.muted,
                )
                .height(20),
            );
        }
        if let Some(age) = bruhs_models::logic::usage_dashboard::reading_age(
            self.loaded,
            crate::EpochMs::now().as_millis() / 1000,
        ) {
            items.push(
                styled(
                    "usage-recent",
                    format!("Latest history load {age}"),
                    colors.muted,
                )
                .height(20),
            );
        }
        if let (Some(first), Some(last)) = (self.data.labels.first(), self.data.labels.last()) {
            items.insert(
                3,
                styled(
                    "usage-range",
                    format!("{first} – {last} (UTC)"),
                    colors.muted,
                )
                .height(22),
            );
        }
        let keys = [
            ("plot-name-a", "plot-amount-a", "plot-activity-a"),
            ("plot-name-b", "plot-amount-b", "plot-activity-b"),
            ("plot-name-c", "plot-amount-c", "plot-activity-c"),
            ("plot-name-d", "plot-amount-d", "plot-activity-d"),
            ("plot-name-e", "plot-amount-e", "plot-activity-e"),
            ("plot-name-f", "plot-amount-f", "plot-activity-f"),
            ("plot-name-g", "plot-amount-g", "plot-activity-g"),
        ];
        let mut sorted = self.data.series.iter().collect::<Vec<_>>();
        sorted.sort_by(|a, b| {
            if cost {
                b.total
                    .priced_subtotal()
                    .unwrap_or(-1.)
                    .total_cmp(&a.total.priced_subtotal().unwrap_or(-1.))
            } else {
                processed(&b.total).cmp(&processed(&a.total))
            }
        });
        for ((name, value, detail), entry) in keys.into_iter().zip(sorted) {
            items.push(
                row([
                    spacer()
                        .width(14)
                        .height(3)
                        .background(colors.tint(entry.provider)),
                    styled(name, entry.provider.label(), theme.body),
                    styled(value, amount(&entry.total), theme.body).width(86),
                ])
                .height(24)
                .center_items(),
            );
            let mut line = activity(entry.total.turns, entry.sessions, false);
            let metric = if cost { Metric::Cost } else { Metric::Tokens };
            if let Some(f) = share(&entry.total, total, metric) {
                line.push_str(&format!(
                    " {} {}",
                    percentage(f),
                    if cost { "cost" } else { "tokens" }
                ));
            }
            line.push_str(&format!(
                " {}",
                if cost {
                    format!("{} tokens", format_tokens(processed(&entry.total)))
                } else {
                    row_cost(&entry.total)
                }
            ));
            let lines = appearance::wrapped_lines(&line, 240., 7.5).max(1);
            items.push(
                label(detail, line)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 12,
                            ..colors.muted
                        },
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(lines * 17),
            );
        }
        column(items).gap(2).width(240)
    }
}

impl Usage {
    pub(in crate::dock::usage) fn wide_history(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let chart = &self.history.chart;
        if self.sources.open
            || self.history.nested()
            || self.filters.is_some()
            || bounds.width < 1000.
            || bounds.height < 670.
            || chart.data.series.is_empty()
        {
            return None;
        }
        let data = self.data.as_ref()?;

        let theme = appearance::theme();
        let width = (bounds.width - 40.).min(1240.);
        let height = (bounds.height - 84.).min(808.);
        let inner = (width - 48.).min(976.).to_u16_saturating();
        let (periods, providers, refresh) = self.selectors();
        let mut tools = vec![styled("dock-title", "Usage", theme.body).width(56)];
        if self.history.load.is_some() {
            tools.push(self.history.button().width(158));
        }
        tools.extend([providers.width(144), spacer(), periods.width(260)]);
        if self.limits.available() {
            tools.push(self.limits.tabs(Some(self.cost)).width(310));
        } else {
            tools.push(
                row([
                    tab(
                        "usage-cost",
                        "Cost",
                        edit(Edit::Metric(Metric::Cost)),
                        self.cost,
                    ),
                    tab(
                        "usage-tokens",
                        "Tokens",
                        edit(Edit::Metric(Metric::Tokens)),
                        !self.cost,
                    ),
                ])
                .width(152),
            );
        }
        let toolbar = column([row(tools).height(34).gap(5).center_items()])
            .padding_xy(12, 8)
            .height(50)
            .background(theme.surface);
        let colors = Colors {
            theme,
            accent: Rgb::from_hex(appearance::prose().palette.accent[4]),
            muted: theme.secondary,
        };
        let overview = chart.summary(colors, self.cost);
        let plot = chart.plot(
            colors,
            inner.saturating_sub(264),
            self.cost,
            self.period == Period::Last24h,
        );
        let h = overview
            .natural_height()
            .max(plot.natural_height())
            .to_u16_saturating();
        let mut body = vec![];
        if let Some(error) = &self.error {
            body.push(label("usage-error", error.clone()).height(38));
        }
        let mut notices = data.notices.clone();
        notices.extend(
            data.local_unpriced_models
                .iter()
                .map(|model| format!("No pricing available for {model}.")),
        );
        if !notices.is_empty() {
            let notice = notices.join("   ·   ");
            let lines = appearance::wrapped_lines(&notice, f64::from(inner), 9.);
            if lines > 3 {
                let mut text = TextBuffer::default();
                text.push(&notice);
                body.push(
                    document(
                        "usage-notice",
                        "Usage notices",
                        text.snapshot().start_at_top(true),
                    )
                    .height(75),
                );
            } else {
                body.push(
                    label("usage-notice", notice)
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(21 * lines),
                );
            }
        }
        body.push(row([overview, plot]).gap(24).height(h));
        body.push(table::totals(&chart.data.total, data, inner, self.cost));
        body.push(
            self.history
                .table
                .view(self.history.breakdown, self.period == Period::Last24h),
        );
        let content = column(body)
            .gap(18)
            .padding_xy(((width - f64::from(inner)) / 2.).to_u16_saturating(), 24)
            .scroll_y_fit("usage-history-scroll")
            .scroll_label("Usage history");
        let close = button("usage-close", "Close", action(Event::Close)).width(70);
        let top = if width >= 1150. {
            row([toolbar, refresh.width(110).height(32), close.height(32)])
                .height(50)
                .padding_xy(10, 0)
                .center_items()
                .background(theme.surface)
        } else {
            column([
                toolbar,
                row([spacer(), refresh.width(110), close])
                    .padding_xy(12, 0)
                    .height(32),
            ])
            .gap(0)
            .height(82)
            .background(theme.surface)
        };
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([top, content])
                .gap(0)
                .background(theme.window)
                .corner_radius(12),
            dismiss: self.dismiss(),
        })
    }
}
