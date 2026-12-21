use super::{Action, Item, Rows};
use peel::{column, label, row, ControlStyle, Theme, View};

const ROW: u16 = 36;
const GROUP: u16 = 26;
const ROW_SPACING: u16 = 2;
const MAX_HEIGHT: u16 = 460;
const DIALOG_CONTROLS: u16 = 2 * 12 + 32 + 32 + 24 + 3 * 8;

fn header(item: &Item) -> u16 {
    if item.leading.is_some() {
        GROUP
    } else {
        0
    }
}

pub(super) fn grouped(rows: Rows) -> Rows {
    rows.with_variable_cells(ROW, |item| ROW + header(item), cell)
        .with_headers(header)
}

fn cell(item: &Item, theme: Theme) -> View<()> {
    let secondary = ControlStyle {
        text: theme.secondary,
        ..Default::default()
    };
    let heading = item.leading.as_deref().map(|group| {
        label("result-group", group)
            .control_style(secondary.clone())
            .height(GROUP)
    });
    let title = label("result-title", item.label.as_ref()).control_style(ControlStyle {
        text: theme.body,
        ..Default::default()
    });
    let hint = item.detail.as_deref().map(|hint| {
        label("result-hint", hint).control_style(ControlStyle {
            trailing: true,
            ..secondary
        })
    });
    let line = row(std::iter::once(title).chain(hint))
        .center_items()
        .height(ROW);
    column(heading.into_iter().chain([line]))
        .gap(0)
        .padding_xy(10, 0)
}

pub(super) fn height(rows: &Rows) -> f64 {
    let mut height = DIALOG_CONTROLS;
    if rows.items().is_empty() {
        height += ROW;
    }
    for item in rows.items() {
        height += ROW + header(item) + ROW_SPACING;
        if height >= MAX_HEIGHT {
            return f64::from(MAX_HEIGHT);
        }
    }
    f64::from(height)
}

pub(super) fn keys(empty: bool, width: f64) -> View<Action> {
    let hint = if empty {
        "Esc close"
    } else if width < 410. {
        "↑ ↓ move  Return select  Esc close"
    } else {
        "↑ ↓ navigate    Return select    Esc close"
    };
    label("command-keys", hint)
        .height(24)
        .control_style(ControlStyle {
            text: crate::appearance::small_label(),
            ..Default::default()
        })
}
