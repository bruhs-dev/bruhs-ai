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

pub(super) fn column_rows(items: Vec<Item>, compact: bool) -> Rows {
    fit_column(Rows::new(items).expect("distinct column keys"), compact)
}

pub(super) fn fit_column(rows: Rows, compact: bool) -> Rows {
    let columns = if compact { 10 } else { 20 };
    let two_lines = rows
        .items()
        .iter()
        .any(|item| item.label.chars().nth(columns).is_some());
    let dated = rows.items().iter().any(|item| item.detail.is_some());
    let height = 52 + if two_lines { 18 } else { 0 } + if dated { 24 } else { 0 };
    rows.with_cells(height, move |item, theme| {
        layout(item, theme, compact && two_lines)
    })
    .with_full_width_cells()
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

const DUE: u16 = 80;
const PRIORITY: u16 = 32;
const GUTTER: u16 = 20;
const COLUMN_GAP: u16 = 8;
const STATUS_SLOT: u16 = 24;
pub(super) const ROW_HEIGHT: u16 = 34;
pub(super) const CHECK_INDENT: u16 = 16;

pub(super) fn list_header(title_only: bool) -> View<Action> {
    let theme = appearance::theme();
    let caption = |key, title: &str, centered, trailing| {
        label(key, title).control_style(ControlStyle {
            text: peel::TextStyle {
                font: appearance::neon_medium(),
                size: 12,
                ..appearance::theme().secondary
            },
            centered,
            trailing,
            ..Default::default()
        })
    };
    let mut columns = vec![
        spacer().width(GUTTER + STATUS_SLOT + COLUMN_GAP - CAPTION_INSET),
        caption("task-column-title", "Title", false, false),
    ];
    if !title_only {
        columns.extend([
            spacer().width(COLUMN_GAP),
            caption("task-column-priority", "Pri", true, false).width(PRIORITY),
            spacer().width(COLUMN_GAP + PRIORITY_CAPTION_LEAD),
            caption("task-column-due", "Due", false, true).width(DUE),
            spacer().width(GUTTER - CAPTION_INSET),
        ]);
    }
    column([
        spacer().height(9),
        row(columns).center_items().gap(0).height(24),
        spacer()
            .height(1)
            .background(appearance::pane_border(theme.window)),
    ])
    .gap(0)
    .height(34)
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
            priority_bars(symbol, &appearance::prose().palette, theme.window).height(10),
            spacer(),
        ])
        .center_items()
        .gap(0),
        None => spacer(),
    };
    let prose = appearance::prose();
    row([
        title_row(item, theme),
        spacer().width(COLUMN_GAP - 1),
        priority.width(PRIORITY),
        spacer().width(COLUMN_GAP + 1),
        label("due", item.detail.as_deref().unwrap_or_default())
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    font: prose.code,
                    ..theme.secondary
                },
                trailing: true,
                ..Default::default()
            })
            .width(DUE),
        spacer().width(GUTTER - SCROLLER_GUTTER),
    ])
    .gap(0)
    .center_items()
}

pub(super) fn title_row(item: &Item, theme: Theme) -> View<()> {
    let prose = appearance::prose();
    let leading = GUTTER + STATUS_SLOT + COLUMN_GAP - CHECK_INDENT - CHECK_CELL_INSET - 1;
    row([
        spacer().width(leading),
        column([
            spacer().height(TITLE_DROP),
            label("title", item.label.as_ref()).control_style(ControlStyle {
                text: peel::TextStyle {
                    font: prose.code,
                    size: 12,
                    foreground: Some(Rgb::from_hex(prose.palette.text[1])),
                    strikethrough: item.checked == Some(true),
                    ..theme.body
                },
                ..Default::default()
            }),
        ])
        .gap(0),
    ])
    .gap(0)
    .center_items()
}

const CHECK_CELL_INSET: u16 = 33;
const CAPTION_INSET: u16 = 2;
const PRIORITY_CAPTION_LEAD: u16 = 2;
const TITLE_DROP: u16 = 8;
const SCROLLER_GUTTER: u16 = 14;
const CARD_BARS_HEIGHT: u16 = 12;
const CARD_TITLE_DROP: u16 = 1;
const CARD_TITLE_GAP: u16 = 6;

pub(super) fn selection(theme: Theme) -> peel::SelectionStyle {
    peel::SelectionStyle {
        fill: appearance::overlay(
            theme.window,
            Rgb::from_hex(appearance::prose().palette.accent[4]),
            24,
        ),
        radius: 8,
    }
}

fn layout(item: &Item, theme: Theme, wrap: bool) -> View<()> {
    use appearance::overlay;
    let palette = appearance::prose().palette;
    let surface = overlay(column_fill(Status::Backlog), theme.surface, 60);
    let bars = priority_bars(item.leading.as_deref(), &palette, surface).height(CARD_BARS_HEIGHT);
    let title = label("title", item.label.as_ref()).control_style(ControlStyle {
        text: peel::TextStyle {
            size: 12,
            foreground: Some(Rgb::from_hex(palette.text[1])),
            ..theme.body
        },
        cell_lines: Some(2),
        wrap_label: wrap,
        ..Default::default()
    });
    let title = if wrap { title.fill_height() } else { title };
    let mut body = vec![row([
        bars,
        column([spacer().height(CARD_TITLE_DROP), title]).gap(0),
    ])
    .gap(CARD_TITLE_GAP)];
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

pub(super) fn column_ink(status: Status, color: u32) -> Rgb {
    let color = Rgb::from_hex(color);
    if status.is_completed() {
        appearance::overlay(appearance::theme().window, color, 70)
    } else {
        color
    }
}

pub(super) fn column_fill(status: Status) -> Rgb {
    let theme = appearance::theme();
    if status.is_completed() {
        theme.window
    } else {
        appearance::overlay(theme.window, theme.surface, 30)
    }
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
                foreground: Some(column_ink(status, palette.text[3])),
                ..appearance::small_action()
            },
            ..Default::default()
        })
        .width(title_width)
        .height(18);
    let badge = label(count_keys[index], count)
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: Some(column_ink(status, palette.text[4])),
                ..appearance::small_action()
            },
            centered: true,
            ..Default::default()
        })
        .height(18 - BADGE_TEXT_DROP);
    let badge = column([spacer().height(BADGE_TEXT_DROP), badge])
        .gap(0)
        .height(18)
        .width(width)
        .corner_radius(9)
        .background(appearance::overlay(
            column_fill(status),
            column_ink(status, palette.surface[2]),
            50,
        ));
    row([
        spacer()
            .width(8)
            .height(8)
            .background(column_ink(status, color))
            .corner_radius(4),
        column([spacer().height(HEADING_TITLE_DROP), title])
            .gap(0)
            .width(title_width)
            .height(HEADING_HEIGHT),
        badge,
        spacer(),
    ])
    .padding_xy(4, 0)
    .gap(6)
    .center_items()
}

pub(super) const HEADING_HEIGHT: u16 = 22;
const HEADING_TITLE_DROP: u16 = 4;
const BADGE_TEXT_DROP: u16 = 3;

#[cfg(test)]
mod board_tests {
    use super::*;

    #[test]
    fn completed_columns_fade_their_contents_over_the_window() {
        let theme = appearance::theme();
        let ink = appearance::prose().palette.text[0];
        assert_eq!(column_ink(Status::Backlog, ink), Rgb::from_hex(ink));
        assert_eq!(
            column_ink(Status::Done, ink),
            appearance::overlay(theme.window, Rgb::from_hex(ink), 70)
        );
        assert_eq!(column_fill(Status::Done), theme.window);
        assert_eq!(
            column_fill(Status::Todo),
            appearance::overlay(theme.window, theme.surface, 30)
        );
    }

    #[test]
    fn board_cards_span_their_column() {
        let rows = column_rows(vec![Item::new(1, "Review")], false);
        assert!(rows.full_width_cells());
    }
}
