use super::{Item, Rows, DISMISS, STOP};
use crate::{appearance, icons};
use peel::{column, label, row, spacer, ControlStyle, Rgb, RowButton, TextStyle, Theme, View};

pub(super) fn build(items: Vec<Item>, compact: bool) -> Rows {
    let desktop = appearance::Desktop::current();
    Rows::with_buttons(
        items,
        [
            RowButton {
                key: STOP,
                width: if compact { 24 } else { 56 },
                icon: compact.then(|| appearance::icon(icons::SQUARE, "").bytes),
            },
            RowButton {
                key: DISMISS,
                width: 24,
                icon: Some(appearance::icon(icons::CLOSE, "").bytes),
            },
        ],
    )
    .expect("unique registry ids")
    .with_variable_cells(
        48,
        move |item| height(item, compact),
        move |item, theme| {
            let _appearance = desktop.enter();
            cell(item, theme, compact)
        },
    )
}

fn height(item: &Item, compact: bool) -> u16 {
    match (item.is_header(), compact, item.footer.is_some()) {
        (true, _, _) => 36,
        (false, true, true) => 110,
        (false, true, false) => 76,
        (false, false, true) => 64,
        (false, false, false) => 48,
    }
}

fn indicator(status: &str) -> View<()> {
    let green = appearance::fruit(0x56ae45, 0x287124);
    if status == "Running" {
        return row((0..3).map(|_| {
            spacer()
                .height(4)
                .width(4)
                .background(green)
                .corner_radius(2)
        }))
        .gap(2)
        .center_items()
        .width(16)
        .height(18);
    }
    let (symbol, color) = match status {
        "Done" => ("✓", green),
        "Stopped" | "Failed" => ("✗", appearance::danger_menu()),
        _ => {
            return label("job-status", status)
                .height(18)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
        }
    };
    label("job-status", symbol)
        .width(16)
        .height(18)
        .control_style(ControlStyle {
            centered: true,
            text: TextStyle {
                size: 14,
                foreground: Some(color),
                ..appearance::theme().body
            },
            ..Default::default()
        })
}

fn kind_badge(kind: &str, theme: Theme, compact: bool) -> View<()> {
    let accent = match kind {
        "Teamwork" => Some(appearance::fruit(0x70abea, 0x225b96)),
        "Subagent" => Some(appearance::fruit(0xbe99de, 0x724c92)),
        "Agent" => Some(appearance::fruit(0x6fc85f, 0x286924)),
        _ => None,
    };
    let bg = accent.map_or_else(
        || Rgb::from_hex(appearance::prose().palette.surface[2]),
        |ink| appearance::overlay(theme.window, ink, 16),
    );
    let size = if compact { 9 } else { 10 };
    let width = appearance::small_action_width(kind, size).min(64) + if compact { 6 } else { 10 };
    label("job-kind", kind)
        .control_style(ControlStyle {
            centered: true,
            text: TextStyle {
                size,
                foreground: accent.or(theme.secondary.foreground),
                ..appearance::small_label()
            },
            ..Default::default()
        })
        .width(width)
        .height(17)
        .background(bg)
        .corner_radius(4)
}

fn cell(item: &Item, theme: Theme, compact: bool) -> View<()> {
    let secondary = TextStyle {
        size: 12,
        ..appearance::small_label()
    };
    if item.is_header() {
        return column([
            label("job-heading", item.label.as_ref()).control_style(ControlStyle {
                text: secondary,
                ..Default::default()
            }),
        ])
        .padding_xy(if compact { 8 } else { 16 }, 7);
    }
    let title = label("job-title", item.label.as_ref())
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::prose().code,
                size: if compact { 12 } else { 14 },
                ..theme.body
            },
            wrap_label: compact,
            cell_lines: Some(if compact { 2 } else { 1 }),
            ..Default::default()
        })
        .height(if compact { 36 } else { 22 });
    let mut parts = vec![indicator(item.detail.as_deref().unwrap_or_default())];
    if let Some(kind) = item.leading.as_deref() {
        parts.push(kind_badge(kind, theme, compact));
    }
    let mut text = vec![title];
    if let Some(caption) = item.footer.as_deref() {
        text.push(
            label("job-subtitle", caption)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 11,
                        ..secondary
                    },
                    wrap_label: compact,
                    cell_lines: Some(if compact { 2 } else { 1 }),
                    ..Default::default()
                })
                .height(if compact { 32 } else { 18 }),
        );
    }
    let mut content = Vec::new();
    if compact {
        content.extend(text);
        parts.push(spacer());
    } else {
        let lines = if item.footer.is_some() { 42 } else { 22 };
        parts.push(column(text).height(lines).gap(2));
    }
    if let Some(time) = item.trailing.as_deref() {
        let size = if compact { 10 } else { 12 };
        parts.push(
            label("job-age", time)
                .control_style(ControlStyle {
                    trailing: true,
                    text: TextStyle { size, ..secondary },
                    ..Default::default()
                })
                .width(appearance::small_action_width(time, size) + 2)
                .height(20),
        );
    }
    let inset = if item.commands.is_none() { 8 } else { 0 };
    let strip = row(parts).center_items();
    if !compact {
        return strip.gap(8).padding_xy(inset + 8, 0);
    }
    content.push(strip.height(22).gap(2));
    column(content).gap(2).padding_xy(inset, 8)
}
