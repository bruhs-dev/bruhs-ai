use super::*;
use hsv::Hsv;
use peel::DrawEvent;
mod hsv;
mod view;

const SATURATION: Key = "theme-picker-saturation";
const BRIGHTNESS: Key = "theme-picker-brightness";
const HUE: Key = "theme-picker-hue";
const HEX: Key = "theme-picker-hex";
const RGB: Key = "theme-picker-rgb";
const AREA_HEIGHT: u16 = 136;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Axis {
    Saturation,
    Brightness,
    Hue,
}

#[derive(Clone)]
pub(crate) enum Change {
    Hex(String),
    Rgb(String),
    Draw(Axis, DrawEvent),
    Done(u64),
}

pub(super) struct Picker {
    role: Role,
    source: Key,
    nonce: u64,
    original: Option<Tokens>,
    preview: Desktop,
    manual: bool,
    alpha: Option<u8>,
    hsv: Hsv,
    hex: String,
    rgb: String,
    error: Option<Key>,
    dragging: Option<Axis>,
}

pub(super) fn trigger(source: Key) -> Key {
    match source {
        "theme-role-canvas" => "theme-picker-canvas",
        "theme-role-accent-fill" => "theme-picker-accent",
        _ => "theme-picker-role",
    }
}

fn width(window: f64) -> f64 {
    (window - 64.).clamp(1., 368.).floor()
}

fn hex_text([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgb_text([r, g, b]: [u8; 3]) -> String {
    format!("{r}, {g}, {b}")
}

impl Draft {
    pub(super) fn picker_event(&mut self, event: Event, window: f64, cx: &mut Context<Action>) {
        let Some(mut picker) = self.picker.take() else {
            if let Event::Swatch(role, source) = event {
                let allowed = match source {
                    "theme-role-canvas" => role == Role::Canvas,
                    "theme-role-accent-fill" => role == Role::AccentFill,
                    "theme-role-value" => self.advanced && self.role == Some(role),
                    _ => false,
                };
                if allowed {
                    self.picker = Some(Box::new(Picker::new(self, role, source)));
                    cx.focus(SATURATION);
                }
            }
            return;
        };
        match event {
            Event::Back => {
                if let Some(colors) = picker.original {
                    self.file.modes.insert(self.mode, colors);
                } else {
                    self.file.modes.remove(&self.mode);
                }
                if !picker.manual {
                    self.manual.retain(|m| *m != self.mode);
                }
                self.preview = picker.preview;
                cx.focus(trigger(picker.source));
                return;
            }
            Event::Picker(Change::Done(id)) if id == picker.nonce => {
                if let Some(field) = picker.error {
                    cx.focus(field);
                } else {
                    cx.focus(picker.source);
                    return;
                }
            }
            Event::Picker(edit) => {
                if let Some(color) = picker.edit(edit, window) {
                    self.color(picker.role, &color);
                }
            }
            _ => {}
        }
        self.picker = Some(picker);
    }
}

impl Picker {
    fn new(draft: &Draft, role: Role, source: Key) -> Self {
        let original = draft.file.modes.get(&draft.mode).cloned();
        let literal = original
            .as_ref()
            .and_then(|colors| colors.get(&role))
            .map_or("", |s| s.trim());
        let [r, g, b, a] =
            bruhs_models::css_color::parse(literal).map_or([0, 0, 0, 255], |c| c.to_rgba8());
        let alpha =
            (a != 255 || literal.starts_with('#') && matches!(literal.len(), 5 | 9)).then_some(a);
        Self {
            role,
            source,
            nonce: nonce(),
            original,
            preview: draft.preview,
            manual: draft.manual.contains(&draft.mode),
            alpha,
            hsv: Hsv::from_rgb([r, g, b], 0.),
            hex: hex_text([r, g, b]),
            rgb: rgb_text([r, g, b]),
            error: None,
            dragging: None,
        }
    }

    fn edit(&mut self, change: Change, window: f64) -> Option<String> {
        let field = match change {
            Change::Hex(value) => {
                self.hex = value;
                self.error = Some(HEX);
                self.hsv = Hsv::from_rgb(hsv::parse_hex(&self.hex)?, self.hsv.hue);
                Some(HEX)
            }
            Change::Rgb(value) => {
                self.rgb = value;
                self.error = Some(RGB);
                self.hsv = Hsv::from_rgb(hsv::parse_rgb(&self.rgb)?, self.hsv.hue);
                Some(RGB)
            }
            Change::Draw(axis, event) => {
                self.adjust(axis, event, window)?;
                None
            }
            Change::Done(_) => return None,
        };
        self.error = None;
        let color = self.hsv.rgb();
        let mut literal = hex_text(color);
        if field != Some(HEX) {
            self.hex.clone_from(&literal);
        }
        if field != Some(RGB) {
            self.rgb = rgb_text(color);
        }
        if let Some(alpha) = self.alpha {
            use std::fmt::Write;
            let _ = write!(literal, "{alpha:02x}");
        }
        Some(literal)
    }

    fn adjust(&mut self, axis: Axis, event: DrawEvent, window: f64) -> Option<()> {
        let value = match axis {
            Axis::Saturation => &mut self.hsv.saturation,
            Axis::Brightness => &mut self.hsv.brightness,
            Axis::Hue => &mut self.hsv.hue,
        };
        let (x, y) = match event {
            DrawEvent::Key {
                key,
                primary: false,
                shift,
            } => {
                let (step, max) = if axis == Axis::Hue {
                    (1., 360.)
                } else {
                    (2., 100.)
                };
                let delta = if shift { 10. } else { step } / max;
                *value = match key.as_str() {
                    "left" | "down" => (*value - delta).max(0.),
                    "right" | "up" => (*value + delta).min(1.),
                    "home" => 0.,
                    "end" => 1.,
                    _ => return None,
                };
                return Some(());
            }
            DrawEvent::Press {
                x, y, pan: false, ..
            } if x.is_finite() && y.is_finite() => {
                self.dragging = Some(axis);
                (x, y)
            }
            DrawEvent::Drag { x, y } if self.dragging == Some(axis) => (x, y),
            DrawEvent::Release { x, y } if self.dragging.take() == Some(axis) => (x, y),
            DrawEvent::Cancel => {
                self.dragging = None;
                return None;
            }
            _ => return None,
        };
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        *value = (x / width(window)).clamp(0., 1.);
        if axis == Axis::Saturation {
            self.hsv.brightness = (1. - y / f64::from(AREA_HEIGHT)).clamp(0., 1.);
        }
        Some(())
    }
}
