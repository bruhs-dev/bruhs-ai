use super::*;
use crate::macos::ink;
use crate::{ControlStyle, RowTooltip, TextStyle};

const WIDTH: u16 = 150;

fn theme() -> Theme {
    let ink = crate::Rgb(0, 0, 0);
    let body = TextStyle {
        font: crate::Font::Monospace,
        size: 12,
        foreground: Some(ink),
        ..Default::default()
    };
    Theme {
        dark: false,
        window: ink,
        surface: ink,
        body,
        secondary: body,
        selection: ink,
        checks: None,
        heading: body,
    }
}

fn cell(text: &str, height: u16, style: ControlStyle) -> Retained<NSView> {
    // SAFETY: These tests create, draw and drop unmounted cells on one thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let tip = RowTooltip {
        label: text.into(),
        content: crate::label("title", text).control_style(style),
        width: WIDTH,
        height,
    };
    let frame = NSRect::new(NSPoint::default(), NSSize::new(WIDTH.into(), height.into()));
    tooltip(mtm, tip, frame, theme()).expect("supported cell")
}

fn style(lines: u8, line_height: Option<f64>) -> ControlStyle {
    ControlStyle {
        text: theme().body,
        cell_lines: Some(lines),
        wrap_label: lines > 1,
        line_height,
        ..Default::default()
    }
}

fn baselines(text: &str, height: u16, style: ControlStyle) -> Vec<f64> {
    ink::row_bands(&ink::draw_at_2x(&cell(text, height, style), WIDTH, height))
        .iter()
        .map(|band| f64::from(band.1) / 2.)
        .collect()
}

fn centered(height: f64) -> f64 {
    let font = style::font(theme().body);
    (height + font.ascender() + font.descender() - 0.5).ceil() / 2.
}

#[test]
fn wrapped_cell_labels_step_by_their_line_height() {
    let two = "HHHHHHHHHHHH HHHHHHHHHHHH";
    for height in [18., 19.5, 21.] {
        let lines = baselines(two, 48, style(2, Some(height)));
        assert_eq!(
            lines,
            [centered(height), centered(height) + height],
            "{height}-point lines"
        );
    }
}

#[test]
fn single_line_cell_labels_center_in_their_line_height() {
    for height in [16., 18., 20., 24.] {
        let lines = baselines("HHH", 24, style(1, Some(height)));
        assert_eq!(lines, [centered(height)], "{height}-point line");
    }
}

#[test]
fn decorated_cell_labels_keep_their_line_height() {
    let struck = |line_height| {
        let mut style = style(1, line_height);
        style.text.strikethrough = true;
        baselines("HHH", 24, style)
    };
    assert_eq!(struck(Some(24.)), [centered(24.)]);
    assert_ne!(struck(None), struck(Some(24.)));
}

#[test]
fn a_cell_label_cut_short_ends_in_an_ellipsis() {
    let shown = |text, line_height| {
        let image = ink::draw_at_2x(&cell(text, 48, style(2, line_height)), WIDTH, 48);
        let rows = ink::row_bands(&image);
        assert_eq!(rows.len(), 2, "{text}: {rows:?}");
        (image, rows[1])
    };
    for line_height in [None, Some(18.)] {
        let (whole, line) = shown("HHHHHHHHHHHH HHHHHHHHHHHH", line_height);
        let (cut, _) = shown("HHHHHHHHHHHH HHHHHHHHHHHH HHHHHHHHHHHH", line_height);
        let end = ink::column_range(&whole, line).1;
        assert!(
            ink::column_range(&cut, line).1 > end,
            "the second line hid the cut at {line_height:?}"
        );
        assert!(
            ink::matches_left_of(&whole, &cut, line, end),
            "the cut squeezed its letters at {line_height:?}"
        );
    }
}
