use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{Rgb, TextStyle, Theme};

pub(super) struct Segment {
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) left: u8,
    pub(super) reset: String,
    pub(super) credits: usize,
}

pub(super) struct Pool {
    pub(super) provider: String,
    pub(super) title: String,
    pub(super) total: String,
    pub(super) summary: String,
    pub(super) members: Vec<Segment>,
}

#[derive(Default)]
pub(super) struct Dashboard {
    pub(super) pools: Vec<Pool>,
    pub(super) pages: Vec<(u64, String, String)>,
}

const CAP: usize = 32;

macro_rules! keys {
    ($prefix:literal, $($n:literal),*) => {
        [$(concat!("usage-", $prefix, "-", stringify!($n))),*]
    };
}
macro_rules! key {
    ($prefix:literal, $i:expr) => {{
        const KEYS: [Key; CAP] = keys!(
            $prefix, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
            22, 23, 24, 25, 26, 27, 28, 29, 30, 31
        );
        KEYS[$i]
    }};
}

fn line(key: Key, text: &str, style: TextStyle, height: u16) -> View<Action> {
    label(key, text.to_owned())
        .height(height)
        .control_style(ControlStyle {
            text: style,
            wrap_label: true,
            ..Default::default()
        })
}

impl Segment {
    fn view(&self, key: Key, theme: Theme, pool: &Pool, active: bool) -> View<Action> {
        let (base, tint) = match (theme.dark, self.left <= 10) {
            (true, false) => (0x292e34, 0x405872),
            (false, false) => (0xe9edf2, 0xbcd5eb),
            (true, true) => (0x392a29, 0x733a39),
            (false, true) => (0xf8eeee, 0xf3c0ba),
        };
        let title = format!("{}% {}", self.left, self.name);
        let mut end = self.reset.trim_start_matches("Resets ").to_owned();
        if self.credits > 0 {
            end.push_str(&format!(" · {} cr", self.credits));
        }
        let text = TextStyle {
            size: 13,
            ..theme.body
        };
        button(key, title.clone(), send(Change::Account(self.id, key)))
            .height(34)
            .enabled(active)
            .background(Rgb::from_hex(base))
            .meter_fill(Rgb::from_hex(tint), self.left)
            .corner_radius(5)
            .control_style(ControlStyle {
                text,
                leading: true,
                text_padding: Some((9, 9)),
                trailing_caption: Some((end, text)),
                ..Default::default()
            })
            .accessibility(format!(
                "{} · {} · {title} left · {} · {} reset credits",
                pool.provider, pool.title, self.reset, self.credits
            ))
    }
}

fn summary_height(note: &str) -> u16 {
    note.lines()
        .map(|line| appearance::wrapped_lines(line, 182., 8.8))
        .fold(0u16, u16::saturating_add)
        .saturating_mul(18)
}

impl Pool {
    fn view(
        &self,
        index: usize,
        at: &mut usize,
        count: usize,
        theme: Theme,
        active: bool,
    ) -> View<Action> {
        let mut left = vec![
            line(key!("pool-title", index), &self.title, theme.body, 23),
            line(
                key!("pool-total", index),
                &self.total,
                TextStyle {
                    size: 26,
                    ..theme.heading
                },
                34,
            ),
        ];
        let note = summary_height(&self.summary);
        if note > 0 {
            left.push(line(
                key!("pool-note", index),
                &self.summary,
                theme.secondary,
                note,
            ));
        }
        let mut bars = vec![];
        for group in self.members.chunks(count) {
            let mut members = vec![];
            for segment in group {
                members.push(segment.view(key!("account", *at), theme, self, active));
                *at += 1;
            }
            bars.push(row(members).height(34).gap(6));
        }
        let bars = column(bars).gap(6);
        let h = bars.natural_height().to_u16_saturating();
        let summary = column(left).gap(4).width(184);
        let content = summary.natural_height().to_u16_saturating();
        row([summary.height(content), bars.height(h)])
            .height(content.max(h).saturating_add(36))
            .gap(16)
            .center_items()
            .padding(18)
            .background(theme.surface)
            .corner_radius(10)
    }
}

impl Usage {
    pub(in crate::dock) fn wide_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if self.prices.open {
            return None;
        }
        let limits = &self.limits;
        if !limits.active {
            return self.wide_history(bounds);
        }
        if self.sources.open || limits.nested() || bounds.width < 960. || bounds.height < 340. {
            return None;
        }
        let data = limits.data.as_ref()?;
        let dashboard = &limits.cards.dashboard;
        let accounts: usize = dashboard.pools.iter().map(|pool| pool.members.len()).sum();
        if accounts == 0
            || accounts > CAP
            || dashboard.pages.len() > CAP
            || dashboard.pools.len() > CAP
            || accounts + dashboard.pages.len() != limits.cards.targets.len()
            || !data.notices.is_empty()
            || dashboard
                .pools
                .iter()
                .any(|p| p.members.is_empty() || p.summary.len() > 580)
        {
            return None;
        }
        let theme = appearance::theme();
        let width = (bounds.width - 40.).min(1240.);
        let height = (bounds.height - 84.).clamp(260., 808.);
        let [env, provider] = limits.selectors();
        let toolbar = row([
            line("dock-title", "Usage", theme.body, 28).width(60),
            env.width(170),
            provider.width(152),
            spacer(),
            limits.tabs(None).width(310),
            button(
                "usage-refresh",
                if limits.loading {
                    "Refreshing…"
                } else {
                    "Refresh"
                },
                send(Change::Refresh),
            )
            .enabled(!limits.loading)
            .width(114),
            button("usage-close", "Close", action(Event::Close)).width(65),
        ])
        .gap(6)
        .height(50)
        .padding_xy(18, 8)
        .center_items()
        .background(theme.surface)
        .corner_radius(10)
        .square_corners(false, true);
        let inner = (width - 48.).min(976.);
        let columns = if inner >= 960. { 3 } else { 2 };
        let mut content = vec![];
        for (key, msg) in [
            ("usage-limit-result", &limits.message),
            ("usage-limit-error", &limits.error),
            ("usage-limit-status", &limits.cards.status),
        ] {
            if let Some(s) = msg {
                let height = appearance::wrapped_lines(s, inner, 9.)
                    .saturating_mul(20)
                    .max(24);
                content.push(line(key, s, theme.secondary, height));
            }
        }
        let mut provider = None;
        let mut at = 0;
        for (i, pool) in dashboard.pools.iter().enumerate() {
            if provider != Some(&pool.provider) {
                content.push(line(
                    key!("pool-provider", i),
                    &pool.provider,
                    TextStyle {
                        size: 15,
                        ..theme.heading
                    },
                    32,
                ));
                provider = Some(&pool.provider);
            }
            content.push(pool.view(i, &mut at, columns, theme, !limits.loading));
        }
        for (i, (id, name, sources)) in dashboard.pages.iter().enumerate() {
            let title = if sources.is_empty() {
                name.clone()
            } else {
                format!("{name} · {sources}")
            };
            content.push(
                row([
                    line(key!("external", i), &title, theme.body, 34),
                    button(
                        key!("manage", i),
                        "Manage usage ↗",
                        send(Change::Select(*id)),
                    )
                    .enabled(!limits.loading)
                    .width(154)
                    .height(32)
                    .accessibility(format!("Manage usage · {title}")),
                ])
                .center_items()
                .height(64)
                .padding_xy(18, 14)
                .background(theme.surface)
                .corner_radius(10),
            );
        }
        let body = column(content)
            .gap(16)
            .padding_xy(((width - inner) / 2.).to_u16_saturating(), 22)
            .scroll_y_fit("usage-pools-scroll")
            .scroll_label("Subscription limits");
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([toolbar, body])
                .gap(0)
                .background(theme.window)
                .corner_radius(12),
            dismiss: self.dismiss(),
        })
    }
}
