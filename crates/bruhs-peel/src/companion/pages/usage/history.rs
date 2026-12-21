use super::*;
use crate::{
    appearance::{prose_for, small_action_width, theme_for, wrapped_lines},
    companion::{phone::display, rows},
};
use bruhs_models::{
    logic::usage_dashboard::{
        cache_hit, cost_per_million, dollars, percentage, pricing_coverage, share,
    },
    num::{ToFloatLossy, ToIntSaturating},
};
use bruhs_ui::tokens::{ThemeMode, DURIAN_400_DARK, PANDAN_400_DARK};
mod plot;

struct Style {
    theme: Theme,
    body: TextStyle,
    strong: TextStyle,
    muted: TextStyle,
    accent: Rgb,
    width: u16,
    inset: u16,
}

impl Style {
    fn new(width: u16, mode: ThemeMode) -> Self {
        let p = prose_for(mode);
        let body = TextStyle {
            size: display(14),
            foreground: Some(Rgb::from_hex(p.palette.text[0])),
            ..p.body
        };
        Self {
            theme: theme_for(mode),
            body,
            strong: TextStyle {
                font: p.strong,
                ..body
            },
            muted: TextStyle {
                foreground: Some(Rgb::from_hex(p.palette.text[3])),
                ..body
            },
            accent: Rgb::from_hex(p.palette.accent[4]),
            width,
            inset: display(12),
        }
    }
    fn inside(&self) -> u16 {
        self.width.saturating_sub(2 * self.inset)
    }
    fn tint(&self, provider: AgentProvider) -> Rgb {
        let pair = |dark, light| Rgb::from_hex(if self.theme.dark { dark } else { light });
        match provider {
            AgentProvider::Claude => self.accent,
            AgentProvider::Codex => pair(0x5b9adf, 0x225b96),
            AgentProvider::Cursor => self.muted.foreground.unwrap_or(self.accent),
            AgentProvider::Antigravity => pair(0xa87fcc, 0x724c92),
            AgentProvider::Grok => pair(PANDAN_400_DARK, 0x286924),
            AgentProvider::OpenCode => pair(DURIAN_400_DARK, 0x7f5707),
            AgentProvider::Acp => pair(0xe864a3, 0x993567),
        }
    }

    fn section(&self, key: Key, title: &str) -> View<Action> {
        heading(key, title.to_uppercase())
            .control_style(ControlStyle {
                text: TextStyle {
                    size: display(11),
                    ..self.muted
                },
                ..Default::default()
            })
            .height(display(18))
    }

    fn note(&self, key: Key, text: &str) -> View<Action> {
        line(key, text, self.muted, self.inside())
    }

    fn card(&self, content: Vec<View<Action>>) -> View<Action> {
        let card = column(content)
            .padding(self.inset)
            .gap(display(5))
            .background(self.theme.surface)
            .corner_radius(display(12));
        let height = card.natural_height().ceil().to_u16_saturating();
        card.height(height)
    }

    fn entry(&self, keys: (Key, Key), label: &str, value: &str, width: u16) -> View<Action> {
        let amount = small_action_width(value, self.strong.size);
        let stacked = amount
            .saturating_add(display(12))
            .saturating_add(small_action_width(label, self.body.size))
            > width;
        let title = line(keys.0, label, self.body, width);
        let number = line(keys.1, value, self.strong, width);
        if stacked {
            let height = (title.natural_height() + number.natural_height()).to_u16_saturating();
            column([title, number]).gap(0).height(height)
        } else {
            row([title, number.width(amount)])
                .center_items()
                .height(display(28))
                .gap(display(12))
        }
    }

    fn swatch(&self, color: Rgb) -> View<Action> {
        spacer()
            .height(2)
            .width(10)
            .background(color)
            .corner_radius(1)
    }
}

fn line(key: Key, text: &str, style: TextStyle, width: u16) -> View<Action> {
    let count = text
        .lines()
        .map(|s| wrapped_lines(s, f64::from(width), f64::from(style.size) * 0.65))
        .fold(0u16, u16::saturating_add);
    label(key, text)
        .height(display(20).saturating_mul(count))
        .control_style(ControlStyle {
            text: style,
            ..Default::default()
        })
}

impl Report {
    pub(super) fn history_page(
        &self,
        views: &mut Vec<View<Action>>,
        data: &MobileUsageHistory,
        width: u16,
        mode: ThemeMode,
    ) {
        let s = Style::new(width, mode);
        let cost = self.metric == Metric::Cost;
        let hourly = self.applied.query.days == 0;
        let total = &data.total;
        let tokens = processed(total);
        let title = if cost {
            "Estimated API cost"
        } else {
            "Processed tokens"
        };
        let amount = if total.turns == 0 {
            "—".into()
        } else if cost {
            row_cost(total)
        } else {
            format_tokens(tokens)
        };
        let sessions = data
            .series
            .iter()
            .map(|e| e.sessions)
            .fold(0u64, u64::saturating_add);
        let dates = if hourly {
            "Rolling 24 hours (UTC)".to_owned()
        } else {
            data.labels
                .first()
                .zip(data.labels.last())
                .map(|(a, b)| format!("{a} to {b} (UTC)"))
                .unwrap_or_default()
        };
        let mut size = display(32);
        while size > display(14) && small_action_width(&amount, size) > s.inside() {
            size -= 1;
        }
        let mut amount_view =
            label("amount", amount)
                .height(display(43))
                .control_style(ControlStyle {
                    text: TextStyle { size, ..s.strong },
                    ..Default::default()
                });
        if !cost && total.turns > 0 {
            amount_view = amount_view.accessibility(format!("{} tokens", plot::exact(tokens)));
        }
        let mut summary = vec![
            s.section("metric", title),
            amount_view,
            s.note(
                "turns",
                &format!("{} measured turns in {sessions} sessions", total.turns),
            ),
            s.note("dates", &dates),
        ];
        if cost && total.turns > 0 {
            summary.push(s.note(
                "pricing",
                &pricing_coverage(total.turns, total.unpriced_turns),
            ));
        }
        if data.partial {
            summary.push(s.note(
                "partial",
                "Some sources are unavailable. Totals may be incomplete.",
            ));
        }
        views.push(s.card(summary));
        if total.turns == 0 {
            views.push(s.note("usage-empty", "No measured turns in this period."));
            return;
        }
        views.push(spacer().height(display(2)));
        self.chart(views, &s, data);
        let mut totals = vec![s.section("usage-totals", "Totals")];
        for (keys, title, count) in [
            (("processed", "processed-value"), "Processed tokens", tokens),
            (
                ("cached", "cached-value"),
                "Cached input",
                total.cache_read.saturating_add(total.cache_write),
            ),
            (
                ("uncached", "uncached-value"),
                "Uncached input",
                total.input,
            ),
            (("output", "output-value"), "Output", total.output),
        ] {
            totals.push(s.entry(keys, title, &format_tokens(count), s.inside()));
        }
        totals.push(s.entry(
            ("savings", "savings-value"),
            "Est. cache savings",
            &data.savings.map_or_else(|| "Unavailable".into(), dollars),
            s.inside(),
        ));
        if data.savings_partial {
            totals.push(s.note("savings-partial", "Priced cache tokens only"));
        }
        views.push(s.card(totals));
        self.types(views, &s, data);
        if cost {
            for (key, title, body, values) in [
                (
                    "usage-speed",
                    "Cost by speed",
                    "speed-values",
                    data.by_speed
                        .iter()
                        .map(|(name, usd)| format!("{name}  {}", dollars(*usd)))
                        .collect::<Vec<_>>(),
                ),
                (
                    "usage-cli",
                    "CLI-reported cost",
                    "cli-values",
                    data.cli_costs
                        .iter()
                        .map(|(name, runs, usd)| format!("{name} ({runs} runs)  {}", dollars(*usd)))
                        .collect(),
                ),
            ] {
                if !values.is_empty() {
                    views.push(s.card(vec![
                        s.section(key, title),
                        line(body, &values.join("\n"), s.body, s.inside()),
                    ]));
                }
            }
        }
        self.breakdown(views, &s, data);
    }

    fn types(&self, views: &mut Vec<View<Action>>, s: &Style, data: &MobileUsageHistory) {
        let cost = self.metric == Metric::Cost;
        let total = &data.total;
        let price = &data.cost;
        let mut entries = vec![s.section(
            "usage-types",
            if cost {
                "Cost by type"
            } else {
                "Tokens by type"
            },
        )];
        let mut sections = Vec::new();
        let mut sum = 0.;
        for (keys, label, provider, tokens, usd) in [
            (
                ("type-input", "type-input-value"),
                "Input",
                AgentProvider::Codex,
                total.input,
                price.input,
            ),
            (
                ("type-read", "type-read-value"),
                "Cache read",
                AgentProvider::Antigravity,
                total.cache_read,
                price.cache_read,
            ),
            (
                ("type-write", "type-write-value"),
                "Cache write",
                AgentProvider::OpenCode,
                total.cache_write,
                price.cache_write,
            ),
            (
                ("type-output", "type-output-value"),
                "Output",
                AgentProvider::Grok,
                total.output,
                price.output,
            ),
        ] {
            let n = if cost { usd } else { tokens.to_f64_lossy() };
            if !n.is_finite() || n <= 0. {
                continue;
            }
            let value = if cost {
                dollars(usd)
            } else {
                format_tokens(tokens)
            };
            let tint = s.tint(provider);
            let entry = s.entry(keys, label, &value, s.inside().saturating_sub(18));
            let h = entry.natural_height().to_u16_saturating();
            entries.push(row([s.swatch(tint), entry]).gap(8).height(h).center_items());
            sum += n;
            sections.push((sum, tint));
        }
        if sum > 0. {
            let mut start = 0;
            let bar = sections.into_iter().map(|(n, tint)| {
                let end = (n / sum * f64::from(s.inside()))
                    .round()
                    .to_u16_saturating();
                let part = spacer().width(end.saturating_sub(start)).background(tint);
                start = end;
                part
            });
            entries.push(row(bar).height(display(10)).gap(0));
            views.push(s.card(entries));
        }
    }

    fn breakdown(&self, views: &mut Vec<View<Action>>, s: &Style, data: &MobileUsageHistory) {
        let cost = self.metric == Metric::Cost;
        let hourly = self.applied.query.days == 0;
        let mut entries = vec![s.section("usage-breakdown", "Breakdown")];
        let tabs = [Breakdown::Model, Breakdown::Day].map(|value| {
            let name = value.label(hourly);
            let active = self.breakdown == value;
            command(name, name, Edit::Breakdown(value))
                .toggled(active)
                .enabled(!active)
                .control_style(ControlStyle {
                    text: if active { s.strong } else { s.muted },
                    fill: active.then_some(s.theme.selection),
                    radius: display(26).max(44) / 2,
                    ..Default::default()
                })
        });
        entries.push(row(tabs).height(display(26).max(44)));
        if self.breakdown == Breakdown::Model {
            let mut models: Vec<_> = data.models.iter().collect();
            if cost {
                models.sort_by(|a, b| {
                    b.2.priced_subtotal()
                        .unwrap_or(-1.)
                        .total_cmp(&a.2.priced_subtotal().unwrap_or(-1.))
                });
            }
            for (key, (provider, name, total)) in ENTRY_KEYS.into_iter().zip(models) {
                let mut info = vec![
                    provider.label().to_owned(),
                    format!("{} tokens", format_tokens(processed(total))),
                ];
                if let Some(part) = share(total, &data.total, self.metric) {
                    info.push(percentage(part));
                }
                let mut rates = Vec::new();
                if let Some(n) = cost_per_million(total) {
                    rates.push(format!("{} per 1M tokens", dollars(n)));
                }
                if let Some(n) = cache_hit(total) {
                    rates.push(format!("{} cache hit", percentage(n)));
                }
                let mut text = format!("{name}  {}\n{}", row_cost(total), info.join("  "));
                if !rates.is_empty() {
                    text.push('\n');
                    text.push_str(&rates.join("  "));
                }
                entries.push(line(key, &text, s.body, s.inside()));
            }
            if data.more_models {
                entries.push(s.note("more-models", "More models are available on the computer."));
            }
        } else {
            for (key, (i, label)) in ENTRY_KEYS
                .into_iter()
                .zip(data.labels.iter().enumerate().rev())
            {
                let mut tokens = Some(0_u64);
                let mut price = Some(0.);
                for entry in &data.series {
                    let point = entry.points.get(i);
                    tokens = tokens.zip(point).map(|(n, v)| n.saturating_add(v.0));
                    price = price.zip(point.and_then(|v| v.1)).map(|(a, b)| a + b);
                }
                let amount = if cost {
                    price.map_or_else(|| "Unpriced".into(), dollars)
                } else {
                    tokens.map_or_else(|| "Unavailable".into(), format_tokens)
                };
                let mut view = line(key, &format!("{label}  {amount}"), s.body, s.inside());
                if let Some(n) = tokens.filter(|_| !cost) {
                    view = view.accessibility(format!("{label}, {} tokens", plot::exact(n)));
                }
                entries.push(view);
            }
        }
        views.push(s.card(entries));
    }
}

// Mobile history is bounded to 90 days, 24 hours or 64 ranked models. Keep
// native identities independent of labels returned by the paired computer.
macro_rules! entry_keys {
    ($($n:literal),*)=> {[$(concat!("usage-entry-",stringify!($n))),*]};
}
const ENTRY_KEYS: [Key; 90] = entry_keys!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73,
    74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89
);
