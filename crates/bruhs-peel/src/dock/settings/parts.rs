use super::*;
pub(super) use code::view::{
    icon_button, icon_button_sized, page, switch_with, text, Setting, CONTENT, CONTROL_WIDTH,
    DISCLOSURE, LINE, OPTION_HEIGHT, ROW_INSET, ROW_PADDING, SELECT_HEIGHT, SMALL,
};
use peel::{Rows, TextStyle};
pub(super) use voice::{card, section, style, tinted, unnamed, Style};

use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::{ButtonStyle, Controls};
use voice::{heading, TITLE_GAP, TITLE_LINE};

pub(super) const FIELD_HEIGHT: u16 = 32;
const GAP: u16 = 8;
const NARROW: f64 = 485.;
const DETAIL_GAP: u16 = 2;
const MARK: u16 = 16;
const CARET: u16 = 16;
const CARET_GAP: u16 = 6;
const MARK_GAP: u16 = 6;

pub(super) fn page_style(width: f64) -> Style {
    let content = width - 2. - 2. * f64::from(ROW_INSET);
    Style {
        stacked: voice::stacked_width(width)
            .or_else(|| (width < NARROW).then(|| content.to_u16_saturating())),
        ..voice::style_at(width)
    }
}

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
    select(key, (name, caption), None, action, s)
}

pub(super) fn marked_dropdown(
    key: Key,
    names: (&str, &str),
    mark: &'static [u8],
    action: Action,
    s: &Style,
) -> View<Action> {
    select(key, names, Some(mark), action, s)
}

fn select(
    key: Key,
    (name, caption): (&str, &str),
    mark: Option<&'static [u8]>,
    action: Action,
    s: &Style,
) -> View<Action> {
    let prose = appearance::prose();
    let control = button(key, caption, action).control_style(ControlStyle {
        svg: mark,
        preserve_svg_color: true,
        svg_size: mark.map(|_| MARK),
        svg_spacing: if mark.is_some() { MARK_GAP } else { 0 },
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
            text_padding: Some((appearance::FIELD_TEXT_INSET, FIELD_HEIGHT / 2)),
            accessibility_label: Some(name.to_owned()),
            ..Default::default()
        })
        .height(FIELD_HEIGHT)
}

pub(super) fn small(
    key: Key,
    title: &str,
    (action, enabled): (Action, bool),
    variant: ButtonStyle,
    s: &Style,
) -> (View<Action>, u16) {
    let controls = appearance::controls();
    let width = Controls::small_width(title, false);
    let button = if enabled {
        controls.small_button(key, title, None, action, variant, s.fill)
    } else {
        controls.small_button_disabled(key, title, action, variant, s.fill)
    };
    (button.width(width).height(SMALL), width)
}

pub(super) fn buttons(buttons: Vec<(View<Action>, u16)>) -> (View<Action>, u16) {
    let gaps = GAP * u16::try_from(buttons.len().saturating_sub(1)).unwrap_or(0);
    let width = gaps + buttons.iter().map(|(_, width)| width).sum::<u16>();
    let row = row(buttons.into_iter().map(|(view, _)| view)).gap(GAP);
    (row, width)
}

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

pub(super) fn described(
    (key, detail_key): (Key, Key),
    (title, detail): (&str, &str),
    (card, height): (View<Action>, u16),
    s: &Style,
) -> (View<Action>, f64) {
    let lines = lines(detail, s);
    let inset = |view: View<Action>, height| {
        row([spacer().width(ROW_INSET - 1), view])
            .gap(0)
            .exact_height(height)
    };
    let total = TITLE_LINE + f64::from(DETAIL_GAP + LINE * lines + TITLE_GAP + height);
    (
        column([
            inset(heading(key, title, s.text), TITLE_LINE),
            spacer().height(DETAIL_GAP),
            inset(
                text(detail_key, detail, s.muted, lines),
                f64::from(LINE * lines),
            ),
            spacer().height(TITLE_GAP),
            card.height(height),
        ])
        .gap(0)
        .exact_height(total),
        total,
    )
}

pub(super) fn framed(view: View<Action>, ring: Rgb, radius: u16) -> View<Action> {
    column([view.corner_radius(radius - 1)])
        .gap(0)
        .padding(1)
        .background(ring)
        .corner_radius(radius)
}

pub(super) fn ruled(rows: Vec<(View<Action>, u16)>) -> View<Action> {
    let s = style();
    let rows = rows
        .into_iter()
        .map(|(row, padding)| padded(row, padding))
        .collect();
    let (card, height) = card(rows, &s);
    card.height(height)
}

pub(super) fn padded(view: View<Action>, padding: u16) -> (View<Action>, u16) {
    let height = view.natural_height().to_u16_saturating();
    let outer = height + 2 * padding;
    let view = column([view.height(height)])
        .gap(0)
        .padding_xy(ROW_INSET, padding)
        .height(outer);
    (view, outer)
}

pub(super) fn disclosure(
    (key, title): (Key, &str),
    (open, name): (bool, &str),
    action: Action,
    s: &Style,
) -> (View<Action>, u16) {
    (
        caret_button((key, title), (open, name), ROW_INSET, action, s),
        DISCLOSURE,
    )
}

pub(super) fn caret_button(
    (key, title): (Key, &str),
    (open, name): (bool, &str),
    inset: u16,
    action: Action,
    s: &Style,
) -> View<Action> {
    let caret = if open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    button(key, title, action).control_style(ControlStyle {
        text: s.title,
        leading: true,
        svg: Some(tinted(caret, s.icon)),
        preserve_svg_color: true,
        svg_size: Some(CARET),
        svg_spacing: CARET_GAP,
        text_padding: Some((inset + 1, 0)),
        line_height: Some(f64::from(LINE)),
        accessibility_label: Some(name.to_owned()),
        ..Default::default()
    })
}

pub(super) fn title(key: Key, value: &str) -> View<Action> {
    let style = TextStyle {
        font: appearance::medium(),
        ..appearance::theme().body
    };
    text(key, value, style, 1)
}
