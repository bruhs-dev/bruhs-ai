use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{TextStyle, Theme};
use std::cell::RefCell;

const GAP: u16 = 4;
const PAD: u16 = 10;
const BADGE_PAD: u16 = 6;
const SWITCH_SPACE: u16 = 60;

pub(super) struct Cards {
    pub(super) switches: Rows,
    cache: RefCell<Option<Cached>>,
}

struct Cached {
    layout: Layout,
    rows: Rows,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Layout {
    width: u16,
    theme: Theme,
    writable: bool,
}

impl Cards {
    pub(super) fn new(switches: Rows) -> Self {
        Self {
            switches,
            cache: RefCell::default(),
        }
    }

    pub(super) fn rows(&self, readonly: &Rows, writable: bool, width: f64) -> Rows {
        let layout = Layout {
            theme: appearance::theme(),
            width: width
                .to_u16_saturating()
                .saturating_sub(2 * PAD + if writable { SWITCH_SPACE } else { 16 }),
            writable,
        };
        let mut cache = self.cache.borrow_mut();
        if let Some(saved) = cache.as_ref().filter(|s| s.layout == layout) {
            return saved.rows.clone();
        }
        let source = if writable { &self.switches } else { readonly };
        let rows = source
            .clone()
            .with_variable_cells(
                96,
                move |item| layout.measure(item).height(),
                move |item, _| layout.view(item),
            )
            .with_plain_checks();
        *cache = Some(Cached {
            layout,
            rows: rows.clone(),
        });
        rows
    }
}

struct Metrics {
    title: u8,
    prompt: u8,
    trigger: u8,
    state: u8,
    trigger_width: u16,
    stacked: bool,
    last: bool,
}

impl Metrics {
    fn height(&self) -> u16 {
        2 * PAD
            + 20 * u16::from(self.title)
            + if self.prompt == 0 {
                0
            } else {
                GAP + 18 * u16::from(self.prompt)
            }
            + GAP
            + 20 * u16::from(self.trigger)
            + if self.stacked {
                GAP + 18 * u16::from(self.state)
            } else {
                0
            }
            + if self.last { GAP + 20 } else { 0 }
    }
}

fn lines(text: &str, style: TextStyle, width: u16, limit: u8) -> u8 {
    let width = f64::from(width.saturating_sub(6).max(1));
    let count = style
        .wrapped_lines(text, width, usize::from(limit))
        .unwrap_or_else(|| {
            usize::from(appearance::wrapped_lines(
                text,
                width,
                f64::from(style.size) * 0.65,
            ))
        });
    u8::try_from(count).unwrap_or(limit).clamp(1, limit)
}

fn text(key: Key, value: &str, style: TextStyle, lines: u8) -> View<()> {
    label(key, value).control_style(ControlStyle {
        text: style,
        wrap_label: lines > 1,
        cell_lines: Some(lines),
        ..Default::default()
    })
}

fn badge_width(value: &str) -> u16 {
    appearance::small_action_width(value, 11).saturating_add(2 * BADGE_PAD + 8)
}

impl Layout {
    fn title(self) -> TextStyle {
        TextStyle {
            size: 14,
            ..self.theme.heading
        }
    }

    fn badge_style(self) -> TextStyle {
        TextStyle {
            size: 11,
            ..self.theme.body
        }
    }

    fn measure(self, item: &Item) -> Metrics {
        let trigger = item.footer_lead.as_deref().unwrap_or_default();
        let state = item.footer.as_deref().unwrap_or_default();
        let trigger_width = badge_width(trigger).min(self.width);
        let state_width = appearance::small_action_width(state, self.theme.secondary.size);
        Metrics {
            title: lines(&item.label, self.title(), self.width, 3),
            prompt: item
                .detail
                .as_deref()
                .map_or(0, |value| lines(value, self.theme.secondary, self.width, 2)),
            trigger: lines(
                trigger,
                self.badge_style(),
                trigger_width.saturating_sub(2 * BADGE_PAD),
                4,
            ),
            state: lines(state, self.theme.secondary, self.width, 3),
            stacked: trigger_width.saturating_add(14).saturating_add(state_width) > self.width,
            trigger_width,
            last: item.trailing.is_some(),
        }
    }

    fn badge(self, key: Key, value: &str, lines: u8, width: u16) -> View<()> {
        let ink = self
            .theme
            .heading
            .foreground
            .unwrap_or(self.theme.selection);
        column([text(key, value, self.badge_style(), lines).fill_height()])
            .padding_xy(BADGE_PAD, 1)
            .background(appearance::overlay(self.theme.surface, ink, 8))
            .corner_radius(4)
            .width(width)
            .height(20 * u16::from(lines))
    }

    fn view(self, item: &Item) -> View<()> {
        let m = self.measure(item);
        let muted = self.theme.secondary;
        let mut parts = vec![text("schedule-title", &item.label, self.title(), m.title)
            .height(20 * u16::from(m.title))];
        if let Some(prompt) = &item.detail {
            parts.push(
                text("schedule-prompt", prompt, muted, m.prompt).height(18 * u16::from(m.prompt)),
            );
        }
        let trigger = self.badge(
            "schedule-trigger",
            item.footer_lead.as_deref().unwrap_or_default(),
            m.trigger,
            m.trigger_width,
        );
        let state = text(
            "schedule-state",
            item.footer.as_deref().unwrap_or_default(),
            muted,
            m.state,
        )
        .height(18 * u16::from(m.state));
        if m.stacked {
            parts.push(trigger);
            parts.push(state);
        } else {
            parts.push(
                row([trigger, state])
                    .center_items()
                    .height(20 * u16::from(m.trigger))
                    .gap(6),
            );
        }
        if let Some(note) = &item.trailing {
            let value = note.strip_prefix("Last run · ").unwrap_or(note);
            parts.push(
                row([
                    text("schedule-last-run", "Last run", muted, 1)
                        .height(18)
                        .width(appearance::small_action_width("Last run", muted.size) + 6),
                    self.badge("schedule-result", value, 1, badge_width(value)),
                ])
                .center_items()
                .height(20)
                .gap(6),
            );
        }
        column(parts).padding(PAD).gap(GAP)
    }
}
