use super::*;
use crate::appearance::{prose_for, small_action_width, wrapped_lines};
use crate::companion::phone::display;
use bruhs_models::num::ToIntSaturating;
use peel::{row, spacer, ControlStyle, Key, Raster, Rect, Rgb, TextStyle};

impl Computer {
    pub(super) fn item(&self, id: u64) -> Item {
        let mut item = Item::new(id, display_name(&self.name));
        if self.task {
            item = item.leading("Task host");
        }
        if let Some(origin) = &self.origin {
            item.detail(origin.as_str())
        } else if self.manage.is_some() {
            item.detail("Address unavailable")
        } else {
            item
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    strong: TextStyle,
    muted: TextStyle,
    width: u16,
    side: u16,
    line: u16,
    gap: u16,
    compact: bool,
}

impl Layout {
    fn new(mode: ThemeMode, bounds: Rect) -> Self {
        let p = prose_for(mode);
        Self {
            strong: TextStyle {
                font: p.strong,
                size: display(14),
                foreground: Some(Rgb::from_hex(p.palette.text[0])),
                ..p.body
            },
            muted: TextStyle {
                size: display(13),
                foreground: Some(Rgb::from_hex(p.palette.text[3])),
                ..p.body
            },
            width: (bounds.width - 32.).max(1.).to_u16_saturating(),
            side: display(16),
            line: display(20),
            gap: display(8).min(14),
            compact: bounds.height < 300.,
        }
    }

    fn heading(&self, key: Key, title: &str) -> View<Action> {
        let mut size = if self.compact {
            display(24).min(26)
        } else {
            display(24)
        };
        while size > 14 && small_action_width(title, size) > self.width {
            size -= 1;
        }
        heading(key, title)
            .height((size * 3 / 2).max(44))
            .control_style(ControlStyle {
                text: TextStyle {
                    size,
                    ..self.strong
                },
                ..Default::default()
            })
    }

    fn text_width(&self) -> u16 {
        self.width.saturating_sub(self.side * 2 + self.gap * 4)
    }

    fn measure(&self, text: &str, size: u16) -> u16 {
        let width = f64::from(self.text_width());
        let advance = f64::from(size) * 0.65;
        let lines = if let Some((scheme, tail)) = text.split_once("://") {
            let prefix = format!("{scheme}://");
            if small_action_width(text, size) > self.text_width() {
                wrapped_lines(&prefix, width, advance)
                    .saturating_add(wrapped_lines(tail, width, advance))
            } else {
                1
            }
        } else {
            wrapped_lines(text, width, advance)
        };
        self.line.saturating_mul(lines)
    }

    fn parts(&self, item: &Item) -> (u16, u16, String) {
        let title = self.measure(&item.label, self.strong.size);
        let subtitle = match (&item.leading, &item.detail) {
            (Some(prefix), Some(detail)) => format!("{prefix}  {detail}"),
            (Some(prefix), None) => prefix.to_string(),
            (None, detail) => detail.as_deref().unwrap_or_default().to_owned(),
        };
        let detail = if subtitle.is_empty() {
            0
        } else {
            self.measure(&subtitle, self.muted.size)
        };
        (title, detail, subtitle)
    }

    fn height(&self, item: &Item) -> u16 {
        let (title, detail, _) = self.parts(item);
        title.saturating_add(detail).saturating_add(34).max(52)
    }

    fn cell(&self, item: &Item, icon: Option<Raster>) -> View<()> {
        let glyph = |key, image| {
            label(key, "")
                .width(self.side)
                .height(self.side)
                .control_style(ControlStyle {
                    image: Some(image),
                    text: self.muted,
                    ..Default::default()
                })
        };
        let (title, detail, subtitle) = self.parts(item);
        let mut labels = vec![label("host", item.label.as_ref())
            .height(title)
            .control_style(ControlStyle {
                text: self.strong,
                cell_lines: Some(u8::MAX),
                ..Default::default()
            })];
        if detail > 0 {
            labels.push(
                label("origin", subtitle)
                    .height(detail)
                    .control_style(ControlStyle {
                        text: self.muted,
                        cell_lines: Some(u8::MAX),
                        ..Default::default()
                    }),
            );
        }
        let image = if let Some(image) = icon {
            image
        } else if item.leading.is_some() {
            asset!("server")
        } else {
            asset!("monitor")
        };
        row([
            glyph("computer", image),
            column(labels)
                .height(title.saturating_add(detail).saturating_add(self.gap / 2))
                .gap(self.gap / 2),
            glyph("next", asset!("chevron-right")),
        ])
        .gap(self.gap)
        .center_items()
        .padding_xy(self.gap, 0)
    }

    fn rows(self, rows: Rows, icon: Option<Raster>) -> Rows {
        rows.with_variable_cells(
            display(74),
            move |item| self.height(item),
            move |item, _| self.cell(item, icon),
        )
        .with_dynamic_type_limit(100)
        .with_full_width_cells()
    }
}

pub(in crate::companion) fn task_rows(mode: ThemeMode, bounds: Rect, rows: Rows) -> Rows {
    Layout {
        gap: display(8),
        ..Layout::new(mode, bounds)
    }
    .rows(rows, Some(asset!("list-checks")))
}

pub(super) fn eligible_hosts(hosts: &[Computer], linked: bool) -> impl Iterator<Item = &Computer> {
    hosts.iter().filter(move |host| !linked || !host.task)
}

impl Paired {
    pub(super) fn show_hosts(&mut self, hosts: Arc<Vec<Computer>>) {
        if self.present.is_some()
            && self
                .link
                .as_ref()
                .is_some_and(|review| review.can_pair() && !review.can_choose(&hosts))
        {
            self.screen = Screen::Setup(setup::Page::Intro);
            return;
        }
        self.link = self.link.take().filter(|review| review.can_choose(&hosts));
        let rows = Rows::new(eligible_hosts(&hosts, self.link.is_some()).map(|host| {
            let key = self.next_host;
            self.next_host = self.next_host.wrapping_add(1);
            host.item(key)
        }))
        .expect("unique host identifiers");
        self.screen = Screen::Choose(hosts, rows)
    }

    pub(super) fn chooser(&self, hosts: &[Computer], rows: &Rows, bounds: Rect) -> View<Action> {
        let linked = self.link.is_some();
        let compact = bounds.height < if linked { 460. } else { 300. };
        let vertical = if compact { 4 } else { 16 };
        let gap = if compact { 4 } else { 8 };
        let s = Layout {
            compact,
            ..Layout::new(self.mode, bounds)
        };
        let p = prose_for(self.mode);
        let title = s.heading("connections", "Connections");
        let size = display(14).min(if compact {
            16
        } else if linked {
            28
        } else {
            20
        });
        let height = (size * 2 + 12).max(44);
        let action = |key, text: &str, icon, action| {
            button(key, text, Action::Connection(action))
                .height(height)
                .control_style(ControlStyle {
                    image: icon,
                    svg_size: Some(size),
                    text: TextStyle { size, ..s.muted },
                    border: Some(Rgb::from_hex(p.palette.surface[2])),
                    radius: 8,
                    ..Default::default()
                })
        };
        let mut views = vec![title];
        if linked {
            let message = "Choose the computer for this linked draft.";
            let size = if compact {
                s.strong.size.min(16)
            } else {
                s.strong.size
            };
            let style = TextStyle {
                size,
                foreground: s.strong.foreground,
                ..s.muted
            };
            let width = f64::from(s.width);
            let lines = style
                .wrapped_lines(message, width, 6)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_else(|| {
                    crate::companion::conversation::review_lines(message, width, size, 6)
                });
            views.push(
                label("choose-link-host", message)
                    .height(lines * (size + 8))
                    .control_style(ControlStyle {
                        text: style,
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        let mut actions = vec![if let Some(review) = &self.link {
            action("dismiss-link", "Cancel", None, review.dismiss())
        } else if self.present.is_some() {
            action(
                "disconnect",
                "Connect a computer",
                Some(asset!("plus")),
                Event::Disconnect,
            )
        } else {
            action("disconnect", "Back", None, Event::Disconnect)
        }];
        if let Some(review) = &self.link {
            if self.present.is_some() && review.can_pair() {
                actions.insert(
                    0,
                    action(
                        "pair-link-host",
                        "Connect a computer",
                        Some(asset!("plus")),
                        Event::Linked(Link::Pair(review.key())),
                    ),
                );
            }
        } else if hosts.iter().any(|h| h.manage.is_some()) {
            actions.push(action(
                "manage-connections",
                "Manage connections",
                None,
                Event::Manage,
            ));
        }
        let free = bounds.height
            - f64::from(2 * vertical + gap * 2)
            - views.iter().map(|v| v.natural_height()).sum::<f64>()
            - if linked { f64::from(gap) } else { 0. }
            - f64::from(height + gap) * f64::from(if actions.len() > 1 { 2u16 } else { 1u16 });
        let limit = free.max(44.).to_u16_saturating();
        let mut total = 0u16;
        for item in rows.items() {
            total = total.saturating_add(s.height(item));
            if total >= limit {
                break;
            }
        }
        let choices = list_box("hosts", "Computers", s.rows(rows.clone(), None), |id| {
            Action::Connection(Event::Choose(id))
        })
        .without_default_selection()
        .height(total.min(limit));
        views.push(choices);
        views.extend(actions);
        views.push(spacer());
        column(views).padding_xy(16, vertical).gap(gap)
    }
}

pub(super) fn managed_list(
    mode: ThemeMode,
    bounds: Rect,
    rows: &Rows,
    back: View<Action>,
    choose: fn(u64) -> Action,
) -> View<Action> {
    let s = Layout::new(mode, bounds);
    column([
        s.heading("manage-title", "Saved connections"),
        list_box(
            "managed-hosts",
            "Saved connections",
            s.rows(rows.clone(), None),
            choose,
        )
        .without_default_selection(),
        back.control_style(ControlStyle {
            text: s.muted,
            ..Default::default()
        }),
    ])
    .padding(16)
    .gap(8)
}
