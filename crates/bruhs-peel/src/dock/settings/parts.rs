//! Card rows and controls shared by Settings pages.
use super::*;
pub(super) use code::view::{
    icon_button, page, switch_with, text, Setting, CONTENT, CONTROL_WIDTH, LINE, OPTION_HEIGHT,
    ROW_INSET, ROW_PADDING, SELECT_HEIGHT, SMALL,
};
use peel::{Rows, TextStyle};
pub(super) use voice::{card, section, style, tinted, Style};

use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::{ButtonStyle, Controls};

pub(super) const FIELD_HEIGHT: u16 = 32;
const GAP: u16 = 8;
const NARROW: f64 = 485.;
const HEADING: u16 = 20;
const DETAIL_GAP: u16 = 2;
const CARD_GAP: u16 = 7;

/// Card styling for a page this wide. Narrow pages put controls under their text.
pub(super) fn page_style(width: f64) -> Style {
    let content = width - 2. - 2. * f64::from(ROW_INSET);
    Style {
        stacked: voice::stacked_width(width)
            .or_else(|| (width < NARROW).then(|| content.to_u16_saturating())),
        ..style()
    }
}

/// The width between a card's left and right insets.
pub(super) fn content(s: &Style) -> u16 {
    s.stacked.unwrap_or(CONTENT - 2 - 2 * ROW_INSET)
}

pub(super) fn dropdown(
    key: Key,
    name: &str,
    caption: &str,
    action: Action,
    s: &Style,
) -> View<Action> {
    let prose = appearance::prose();
    let control = button(key, caption, action).control_style(ControlStyle {
        text: TextStyle {
            font: prose.code,
            size: 14,
            foreground: s.text.foreground,
            ..prose.body
        },
        leading: true,
        text_padding: Some((10, 0)),
        accessory: Some((tinted(icons::CHEVRON_DOWN, s.icon), 16)),
        accessibility_label: Some(format!("{name}, {caption}")),
        ..Default::default()
    });
    column([control.background(s.field).corner_radius(7)])
        .gap(0)
        .padding(1)
        .background(s.field_ring)
        .corner_radius(8)
        .height(SELECT_HEIGHT)
}

/// The open choices of a [`dropdown`], under it.
pub(super) fn choices(
    (key, name): (Key, &'static str),
    names: Vec<String>,
    selected: Option<usize>,
    pick: fn(u64) -> Action,
    s: &Style,
) -> (View<Action>, u16) {
    let rows = Rows::new((0u64..).zip(names).map(|(id, name)| Item::new(id, name)))
        .expect("one row per choice");
    let count = u16::try_from(rows.items().len().min(6)).unwrap_or(6);
    let height = OPTION_HEIGHT * count + 2;
    let mut list = list_box(key, name, rows, pick)
        .wrap_navigation()
        .width(CONTROL_WIDTH.min(content(s)))
        .height(height);
    if let Some(at) = selected {
        list = list.initial_selection(at as u64).active_row(at as u64);
    }
    let inset = spacer().width(ROW_INSET);
    let row = if s.stacked.is_some() {
        row([inset, list, spacer()])
    } else {
        row([spacer(), list, inset])
    };
    let outer = height + 2 * GAP;
    (
        column([spacer().height(GAP), row.gap(0).height(height)])
            .gap(0)
            .height(outer),
        outer,
    )
}

pub(super) fn field(
    key: Key,
    (placeholder, name): (&str, &str),
    value: &str,
    change: fn(String) -> Action,
    s: &Style,
) -> View<Action> {
    input(key, placeholder, value, change)
        .control_style(ControlStyle {
            fill: Some(s.field),
            border: Some(s.field_ring),
            radius: 8,
            text: TextStyle {
                font: appearance::prose().code,
                size: 14,
                ..s.text
            },
            placeholder: s.muted.foreground,
            text_padding: Some((10, FIELD_HEIGHT / 2)),
            accessibility_label: Some(name.to_owned()),
            ..Default::default()
        })
        .height(FIELD_HEIGHT)
}

/// A compact button and the width it needs.
pub(super) fn small(
    key: Key,
    title: &str,
    (action, enabled): (Action, bool),
    variant: ButtonStyle,
    s: &Style,
) -> (View<Action>, u16) {
    let controls = appearance::controls();
    let width = Controls::small_width(title, false) + 4;
    let button = if enabled {
        controls.small_button(key, title, None, action, variant, s.fill)
    } else {
        controls.small_button_disabled(key, title, action, variant, s.fill)
    };
    (button.width(width).height(SMALL), width)
}

/// Buttons side by side, and the width they need.
pub(super) fn buttons(buttons: Vec<(View<Action>, u16)>) -> (View<Action>, u16) {
    let gaps = GAP * u16::try_from(buttons.len().saturating_sub(1)).unwrap_or(0);
    let width = gaps + buttons.iter().map(|(_, width)| width).sum::<u16>();
    let row = row(buttons.into_iter().map(|(view, _)| view)).gap(GAP);
    (row, width)
}

/// Content across the whole card, between its insets.
pub(super) fn inset(view: View<Action>, height: u16) -> (View<Action>, u16) {
    let outer = height + 2 * ROW_PADDING;
    (
        column([
            spacer().height(ROW_PADDING),
            row([spacer().width(ROW_INSET), view, spacer().width(ROW_INSET)])
                .gap(0)
                .height(height),
        ])
        .gap(0)
        .height(outer),
        outer,
    )
}

pub(super) fn button_row(items: Vec<(View<Action>, u16)>) -> (View<Action>, u16) {
    let (view, width) = buttons(items);
    inset(
        row([view.width(width), spacer()]).gap(0).height(SMALL),
        SMALL,
    )
}

pub(super) fn lines(value: &str, s: &Style) -> u16 {
    value
        .lines()
        .map(|line| voice::stacked_lines(line, content(s)))
        .sum::<u16>()
        .max(1)
}

pub(super) fn note(key: Key, value: &str, s: &Style) -> (View<Action>, u16) {
    let lines = lines(value, s);
    inset(text(key, value, s.muted, lines), LINE * lines)
}

/// A card under a heading with a line of explanation.
pub(super) fn described(
    (key, detail_key): (Key, Key),
    (title, detail): (&str, &str),
    (card, height): (View<Action>, u16),
    s: &Style,
) -> (View<Action>, u16) {
    let lines = lines(detail, s);
    let heading = |view: View<Action>, height| {
        row([spacer().width(ROW_INSET - 1), view])
            .gap(0)
            .height(height)
    };
    let total = HEADING + DETAIL_GAP + LINE * lines + CARD_GAP + height;
    (
        column([
            heading(text(key, title, s.text, 1), HEADING),
            spacer().height(DETAIL_GAP),
            heading(text(detail_key, detail, s.muted, lines), LINE * lines),
            spacer().height(CARD_GAP),
            card.height(height),
        ])
        .gap(0)
        .height(total),
        total,
    )
}

/// A one-point ring around card content.
pub(super) fn framed(view: View<Action>, ring: Rgb, radius: u16) -> View<Action> {
    column([view.corner_radius(radius - 1)])
        .gap(0)
        .padding(1)
        .background(ring)
        .corner_radius(radius)
}

/// Settings rows of any height in one card, a divider between them.
pub(super) fn ruled(rows: Vec<(View<Action>, u16)>) -> View<Action> {
    let s = style();
    let rows = rows
        .into_iter()
        .map(|(row, padding)| {
            let height = row.natural_height().to_u16_saturating();
            let outer = height + 2 * padding;
            (
                column([row.height(height)])
                    .gap(0)
                    .padding_xy(ROW_INSET, padding)
                    .height(outer),
                outer,
            )
        })
        .collect();
    let (card, height) = card(rows, &s);
    card.height(height)
}

pub(super) fn title(key: Key, value: &str) -> View<Action> {
    text(key, value, style().title, 1)
}
