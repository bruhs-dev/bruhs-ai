use super::*;
use peel::{Rgb, Theme};

pub(super) fn card(row: &Item, priority: Priority, due: Option<&str>) -> Item {
    let mut card = Item::new(row.id, row.label.clone());
    if let Some(due) = due {
        card = card.detail(due);
    }
    if let Some(symbol) = priority_symbol(priority) {
        card = card.leading(symbol);
    }
    card
}

fn priority_symbol(priority: Priority) -> Option<&'static str> {
    match priority {
        Priority::Urgent => Some("‼"),
        Priority::High => Some("▲"),
        Priority::Medium => Some("◆"),
        Priority::Low => Some("▼"),
        Priority::None => None,
    }
}

pub(super) fn column_rows(items: Vec<Item>) -> Rows {
    let two_lines = items.iter().any(|i| i.label.chars().nth(20).is_some());
    let dated = items.iter().any(|i| i.detail.is_some());
    let height = 52 + if two_lines { 18 } else { 0 } + if dated { 24 } else { 0 };
    Rows::new(items)
        .expect("distinct column keys")
        .with_cells(height, layout)
}

fn priority_bars(
    symbol: Option<&str>,
    palette: &bruhs_ui::tokens::Palette,
    surface: Rgb,
) -> View<()> {
    use appearance::overlay;
    use bruhs_ui::tokens::DURIAN_400_DARK;
    let (filled, ink) = match symbol {
        Some("‼") => (4, 0xf06b65),
        Some("▲") => (3, palette.accent[3]),
        Some("◆") => (2, DURIAN_400_DARK),
        Some("▼") => (1, 0x5b9adf),
        _ => (0, palette.text[5]),
    };
    row((0..4).map(|i| {
        let color = if i < filled {
            Rgb::from_hex(ink)
        } else {
            overlay(surface, Rgb::from_hex(ink), 25)
        };
        column([
            spacer(),
            spacer()
                .height(4 + 2 * i)
                .background(color)
                .corner_radius(1),
        ])
        .width(2)
        .gap(0)
    }))
    .gap(1)
    .width(11)
    .height(13)
}

const DUE: u16 = 92;
const PRIORITY: u16 = 48;

pub(super) fn list_header() -> View<Action> {
    let theme = appearance::theme();
    let caption = |key, title: &str, centered, trailing| {
        label(key, title).control_style(ControlStyle {
            text: appearance::small_action(),
            centered,
            trailing,
            ..Default::default()
        })
    };
    let line = || {
        spacer().height(1).background(appearance::overlay(
            theme.window,
            theme.body.foreground.unwrap_or(theme.surface),
            10,
        ))
    };
    column([
        line(),
        row([
            spacer().width(33),
            caption("task-column-title", "Title", false, false),
            caption("task-column-priority", "Pri", true, false).width(PRIORITY),
            caption("task-column-due", "Due", false, true).width(DUE),
            spacer().width(14),
        ])
        .center_items()
        .gap(0),
        line(),
    ])
    .gap(0)
    .height(32)
}

pub(super) fn list_row(item: &Item, theme: Theme) -> View<()> {
    let symbol = item.trailing.as_deref().and_then(|name| {
        [
            Priority::Urgent,
            Priority::High,
            Priority::Medium,
            Priority::Low,
        ]
        .into_iter()
        .find(|p| p.label() == name)
        .and_then(priority_symbol)
    });
    let priority = match symbol {
        Some(_) => row([
            spacer(),
            priority_bars(symbol, &appearance::prose().palette, theme.window),
            spacer(),
        ])
        .center_items()
        .gap(0),
        None => spacer(),
    };
    row([
        label("title", item.label.as_ref()).control_style(ControlStyle {
            text: peel::TextStyle {
                strikethrough: item.checked == Some(true),
                ..theme.body
            },
            ..Default::default()
        }),
        priority.width(PRIORITY),
        label("due", item.detail.as_deref().unwrap_or_default())
            .control_style(ControlStyle {
                text: theme.secondary,
                trailing: true,
                ..Default::default()
            })
            .width(DUE),
    ])
    .gap(0)
    .center_items()
}

fn layout(item: &Item, theme: Theme) -> View<()> {
    use appearance::overlay;
    let palette = appearance::prose().palette;
    let surface = overlay(theme.window, theme.surface, 72);
    let bars = priority_bars(item.leading.as_deref(), &palette, surface);
    let title = label("title", item.label.as_ref()).control_style(ControlStyle {
        text: peel::TextStyle {
            size: 12,
            foreground: Some(Rgb::from_hex(palette.text[1])),
            ..theme.body
        },
        cell_lines: Some(2),
        ..Default::default()
    });
    let mut body = vec![row([bars, title]).gap(8)];
    if let Some(date) = &item.detail {
        body.push(
            label("due", date.as_ref())
                .control_style(ControlStyle {
                    text: theme.secondary,
                    ..Default::default()
                })
                .height(16),
        );
    }
    let content = column(body)
        .gap(8)
        .padding(12)
        .background(surface)
        .corner_radius(7);
    let border = overlay(surface, Rgb::from_hex(palette.surface[3]), 30);
    column([
        column([content])
            .padding(1)
            .background(border)
            .corner_radius(8),
        spacer().height(8),
    ])
    .gap(0)
}

pub(super) fn heading(index: usize, status: Status, count: usize) -> View<Action> {
    let palette = appearance::prose().palette;
    let color = match status {
        Status::InProgress => palette.accent[3],
        Status::Done => bruhs_ui::tokens::PANDAN_400_DARK,
        Status::Todo => palette.text[3],
        _ => palette.text[4],
    };
    let count_keys = [
        "board-backlog-count",
        "board-todo-count",
        "board-progress-count",
        "board-done-count",
    ];
    let count = count.to_string();
    let width = 12 + 8 * u16::try_from(count.len()).expect("decimal digits");
    let title_width = u16::try_from(status.label().len()).expect("short status") * 8 + 1;
    let title = label(HEADINGS[index], status.label())
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: Some(Rgb::from_hex(palette.text[3])),
                ..appearance::small_action()
            },
            ..Default::default()
        })
        .width(title_width)
        .height(18);
    let badge = label(count_keys[index], count)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            centered: true,
            ..Default::default()
        })
        .height(18)
        .width(width)
        .corner_radius(9)
        .background(appearance::overlay(
            appearance::theme().window,
            Rgb::from_hex(palette.surface[2]),
            60,
        ));
    row([
        spacer()
            .width(8)
            .height(8)
            .background(Rgb::from_hex(color))
            .corner_radius(4),
        title,
        badge,
        spacer(),
    ])
    .padding_xy(4, 0)
    .gap(7)
    .center_items()
}
