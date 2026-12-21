use super::*;
use crate::{
    appearance::{prose_for, small_action_width, wrapped_lines},
    companion::{phone::display, rows},
};
use bruhs_models::{agent_extensions::quota_countdown, logic::usage_dashboard::reading_age};
use bruhs_ui::tokens::ThemeMode;
use std::collections::BTreeMap;

struct Segment {
    used: u8,
    detail: String,
    lines: u8,
}

struct Window {
    provider: String,
    title: String,
    left: String,
    age: Option<String>,
    first: bool,
    last: bool,
    stacked: bool,
    wrap_age: bool,
    width: u16,
    height: u16,
    segments: Vec<Segment>,
}

fn segment(account: &MobileLimit, shared: bool, now: i64, width: u16) -> Segment {
    let mut detail = if shared {
        format!("Account {}  ", account.account_number)
    } else {
        String::new()
    };
    let reset = account.resets_at.map_or_else(
        || "No reset time".into(),
        |at| format!("Resets {}", quota_countdown(at, now)),
    );
    detail.push_str(&reset);
    if shared && account.pool_refill > 0 {
        detail.push_str(&format!("  +{}% of pool", account.pool_refill));
    }
    if let Some(pace) = &account.pace {
        detail.push_str("  ");
        detail.push_str(pace);
    }
    let lines = wrapped_lines(&detail, f64::from(width), f64::from(display(13)) * 0.65);
    Segment {
        used: account.used_percent.min(100),
        detail,
        lines: u8::try_from(lines).unwrap_or(u8::MAX),
    }
}

pub(super) fn windows(
    data: &MobileLimits,
    provider: Option<&str>,
    now: i64,
    mobile_width: Option<u16>,
) -> Rows {
    let order = [
        "Codex",
        "Claude",
        "Grok",
        "OpenCode",
        "Antigravity",
        "Cursor",
    ];
    let mut groups = BTreeMap::new();
    for (id, record) in (0u64..).zip(&data.rows) {
        if provider.is_some_and(|name| name != record.provider)
            || record.resets_at.is_some_and(|t| t <= now)
        {
            continue;
        }
        let rank = order
            .iter()
            .position(|p| *p == record.provider)
            .unwrap_or(order.len());
        groups
            .entry((rank, &record.provider))
            .or_insert_with(Vec::new)
            .push((id, record));
    }
    let mut items = Vec::new();
    let mut cards = BTreeMap::new();
    for ((_, provider), windows) in groups {
        let age = windows
            .iter()
            .map(|(_, w)| w.observed_at)
            .min()
            .and_then(|at| reading_age(at, now))
            .map(|s| format!("Updated {s}"));
        let mut by_name = BTreeMap::new();
        let mut pooled: Vec<Vec<_>> = Vec::new();
        for (id, window) in windows {
            let slot = *by_name.entry(window.name.as_str()).or_insert_with(|| {
                pooled.push(Vec::new());
                pooled.len() - 1
            });
            pooled[slot].push((id, window));
        }
        for (index, accounts) in pooled.iter().enumerate() {
            let (id, window) = accounts[0];
            let title = &window.name;
            let left = format!("{}% left", window.pool_left);
            let width = mobile_width
                .unwrap_or(390)
                .saturating_sub(display(32))
                .max(1);
            let segments: Vec<_> = accounts
                .iter()
                .map(|(_, a)| segment(a, accounts.len() > 1, now, width))
                .collect();
            let detail = segments
                .iter()
                .map(|s| s.detail.as_str())
                .collect::<Vec<_>>()
                .join(". ");
            let mut item = Item::new(id, format!("{provider}, {title}, {left}")).detail(detail);
            if let Some(age) = &age {
                item = item.footer(age.as_str(), None);
            }
            items.push(item);
            let first = index == 0;
            let last = index + 1 == pooled.len();
            let stacked = display(10) >= 15;
            let wrap_age = age.as_ref().is_some_and(|age| {
                small_action_width(provider, display(16))
                    .saturating_add(33)
                    .saturating_add(small_action_width(age, display(13)))
                    > width
            });
            let mut height = display(if first {
                if wrap_age {
                    72
                } else {
                    53
                }
            } else {
                14
            });
            height = height.saturating_add(display(if stacked { 54 } else { 31 }));
            for s in &segments {
                height = height
                    .saturating_add(display(24))
                    .saturating_add(display(20).saturating_mul(u16::from(s.lines)));
            }
            height = height.saturating_add(display(if last { 20 } else { 4 }));
            cards.insert(
                id,
                Window {
                    provider: provider.clone(),
                    title: title.clone(),
                    left,
                    age: age.clone(),
                    first,
                    last,
                    stacked,
                    wrap_age,
                    width,
                    height,
                    segments,
                },
            );
        }
    }
    let rows = Rows::new(items).expect("one first reading per provider window");
    if mobile_width.is_none() {
        return rows.with_cells(56, |item, theme| {
            label("quota", item.label.as_ref())
                .height(56)
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                })
        });
    }
    let cards = Arc::new(cards);
    let heights = cards.clone();
    rows.with_variable_cells(
        160,
        move |item| heights[&item.id].height,
        move |item, theme| cards[&item.id].layout(theme),
    )
    .with_dynamic_type_limit(100)
}

impl Window {
    fn layout(&self, theme: Theme) -> View<()> {
        let p = prose_for(if theme.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        });
        let muted = TextStyle {
            size: display(13),
            foreground: Some(Rgb::from_hex(p.palette.text[3])),
            ..p.body
        };
        let strong = TextStyle {
            font: p.strong,
            foreground: Some(Rgb::from_hex(p.palette.text[0])),
            ..p.body
        };
        let caption = |key, name: &str, text| {
            label(key, name).control_style(ControlStyle {
                text,
                ..Default::default()
            })
        };
        let mut parts = Vec::new();
        let divider = Rgb::from_hex(p.palette.surface[2]);
        if self.first {
            let raster = self
                .provider
                .to_ascii_lowercase()
                .parse::<AgentProvider>()
                .ok()
                .and_then(rows::logo)
                .unwrap_or(asset!("gauge"));
            let title = row([
                label("logo", "")
                    .width(21)
                    .height(21)
                    .control_style(ControlStyle {
                        text: strong,
                        image: Some(raster),
                        ..Default::default()
                    }),
                caption(
                    "provider",
                    &self.provider,
                    TextStyle {
                        size: display(16),
                        ..strong
                    },
                )
                .height(display(24)),
            ])
            .gap(8)
            .center_items();
            let age = self.age.as_deref().unwrap_or("");
            let detail = caption("updated", age, muted).height(display(22));
            parts.push(spacer().height(display(13)));
            parts.push(if self.wrap_age {
                column([title.height(display(24)), detail])
                    .gap(display(3))
                    .height(display(49))
            } else {
                row([title, detail.width(small_action_width(age, muted.size))])
                    .gap(4)
                    .center_items()
                    .height(display(26))
            });
            parts.push(spacer().height(display(if self.wrap_age { 10 } else { 14 })));
        } else {
            parts.push(spacer().height(1).background(divider));
            parts.push(spacer().height(display(14).saturating_sub(1)));
        }
        let title = caption(
            "quota",
            &self.title,
            TextStyle {
                size: display(14),
                ..muted
            },
        )
        .height(display(21));
        let left = caption(
            "left",
            &self.left,
            TextStyle {
                size: display(17),
                ..strong
            },
        )
        .height(display(25));
        parts.push(if self.stacked {
            column([title, left]).gap(display(5)).height(display(54))
        } else {
            row([
                title,
                left.width(small_action_width(&self.left, display(17))),
            ])
            .gap(4)
            .center_items()
            .height(display(31))
        });
        for segment in &self.segments {
            let color = match (segment.used >= 90, theme.dark) {
                (true, true) => Rgb::from_hex(0xf8a09c),
                (true, false) => Rgb::from_hex(0x972631),
                (false, true) => Rgb::from_hex(0x7fcc6e),
                (false, false) => Rgb::from_hex(0x235820),
            };
            let filled = u16::try_from(u32::from(self.width) * u32::from(100 - segment.used) / 100)
                .unwrap_or(self.width);
            parts.push(spacer().height(display(6)));
            parts.push(
                row([
                    spacer()
                        .width(filled)
                        .background(color)
                        .corner_radius(display(4)),
                    spacer(),
                ])
                .gap(0)
                .height(display(8))
                .background(divider)
                .corner_radius(display(4)),
            );
            parts.push(spacer().height(display(6)));
            parts.push(
                label("account", &segment.detail)
                    .height(display(20).saturating_mul(u16::from(segment.lines)))
                    .control_style(ControlStyle {
                        text: muted,
                        cell_lines: Some(segment.lines),
                        ..Default::default()
                    }),
            );
            parts.push(spacer().height(display(4)));
        }
        let card = column(parts)
            .gap(0)
            .padding_xy(display(16), 0)
            .background(theme.surface)
            .corner_radius(display(12))
            .square_corners(!self.first, !self.last);
        if self.last {
            column([card, spacer().height(display(12))]).gap(0)
        } else {
            card
        }
    }
}
