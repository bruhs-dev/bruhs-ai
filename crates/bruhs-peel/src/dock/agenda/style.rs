use super::*;
use peel::{Rgb, TextStyle};

pub(super) const RAIL_CONTENT: u16 = 239;
pub(super) const LABEL_INSET: u16 = 2;
pub(super) const RAIL_WIDTH: u16 = RAIL_CONTENT + 13;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Ghost,
    Outline,
    Soft,
}

fn hex(value: u32) -> Rgb {
    Rgb::from_hex(value)
}

pub(super) fn neon(size: u16, color: u32) -> TextStyle {
    TextStyle {
        font: appearance::prose().code,
        size,
        foreground: Some(hex(color)),
        ..appearance::theme().body
    }
}

pub(super) fn section(key: Key, title: &str, top: u16, height: u16) -> View<Action> {
    let palette = appearance::prose().palette;
    let width = u16::try_from(title.chars().count()).unwrap_or(u16::MAX / 8) * 31 / 4 + 3;
    let line = appearance::overlay(appearance::sidebar(), hex(palette.surface[2]), 80);
    row([
        spacer().width(5),
        column([
            spacer().height(top),
            label(key, title).control_style(ControlStyle {
                text: appearance::small_label(),
                ..Default::default()
            }),
        ])
        .gap(0)
        .width(width),
        spacer().width(8),
        column([
            spacer().height(top + 6),
            column([spacer(), spacer().height(1).background(line), spacer()])
                .gap(0)
                .height(2),
            spacer(),
        ])
        .gap(0),
        spacer().width(1),
    ])
    .gap(0)
    .height(height)
}

pub(super) fn heading(key: Key, title: &str) -> View<Action> {
    let palette = appearance::prose().palette;
    label(key, title)
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::medium(),
                size: 12,
                foreground: Some(hex(palette.text[3])),
                ..appearance::theme().body
            },
            line_height: Some(18.),
            ..Default::default()
        })
        .height(18)
}

pub(super) fn lines(text: &str, width: u16, size: u16) -> u16 {
    let per_line = (u32::from(width) * 8 / (u32::from(size) * 5)).max(1);
    let mut count = 1;
    let mut used = 0;
    for word in text.split_whitespace() {
        let length = u32::try_from(word.chars().count()).unwrap_or(u32::MAX);
        let next = if used == 0 { length } else { used + 1 + length };
        if next > per_line && used > 0 {
            count += 1;
            used = length;
        } else {
            used = next;
        }
    }
    count
}

pub(super) fn note(key: Key, text: &str, color: u32, width: u16) -> View<Action> {
    let height = (lines(text, width, 11) * 33).div_ceil(2);
    label(key, text)
        .control_style(ControlStyle {
            text: neon(11, color),
            wrap_label: true,
            line_height: Some(16.5),
            ..Default::default()
        })
        .height(height)
}

pub(super) fn inset(view: View<Action>, height: u16) -> View<Action> {
    row([spacer().width(LABEL_INSET), view])
        .gap(0)
        .height(height)
}

pub(super) fn small_width(title: &str) -> u16 {
    u16::try_from(title.chars().count()).unwrap_or(u16::MAX / 8) * 31 / 4 + 18
}

pub(super) fn small_button(
    key: Key,
    title: &str,
    action: Action,
    kind: Kind,
    enabled: bool,
) -> View<Action> {
    let palette = appearance::prose().palette;
    let theme = appearance::theme();
    let canvas = theme.window;
    let ink = hex(palette.text[0]);
    let dim = |color: Rgb, percent| {
        if enabled {
            color
        } else {
            appearance::overlay(canvas, color, percent)
        }
    };
    let (foreground, fill, border) = match kind {
        Kind::Ghost => (ink, None, None),
        Kind::Outline => (ink, None, Some(appearance::overlay(canvas, ink, 15))),
        Kind::Soft => {
            let tint = appearance::overlay(
                canvas,
                hex(palette.accent[4]),
                if theme.dark { 16 } else { 14 },
            );
            (
                hex(palette.accent[1]),
                Some(tint),
                Some(appearance::overlay(tint, hex(palette.accent[3]), 20)),
            )
        }
    };
    let control = button(key, title, action)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(dim(foreground, 90)),
                ..appearance::small_action()
            },
            border: border.map(|color| dim(color, 60)),
            radius: 8,
            ..Default::default()
        })
        .enabled(enabled)
        .width(small_width(title))
        .height(28);
    match fill {
        Some(color) => control.background(dim(color, 60)).corner_radius(8),
        None => control,
    }
}

pub(super) fn wrap(items: Vec<(View<Action>, u16)>, gap: u16, width: u16) -> Vec<View<Action>> {
    let mut rows: Vec<Vec<View<Action>>> = Vec::new();
    let mut used = 0;
    for (item, size) in items {
        match rows.last_mut() {
            Some(row) if used + gap + size <= width => {
                row.push(spacer().width(gap));
                row.push(item);
                used += gap + size;
            }
            _ => {
                rows.push(vec![spacer().width(LABEL_INSET), item]);
                used = size;
            }
        }
    }
    rows.into_iter()
        .map(|mut items| {
            items.push(spacer());
            row(items).gap(0).height(28)
        })
        .collect()
}
