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
    ink::rows(&ink::draw(&cell(text, height, style), WIDTH, height))
        .iter()
        .map(|band| f64::from(band.1) / 2.)
        .collect()
}

fn centered(height: f64) -> f64 {
    let font = style::font(theme().body);
    (height + font.ascender() + font.descender() - 0.5).ceil() / 2.
}
