use super::*;
use crate::dock::settings::parts::{content, icon_button, Setting, Style, CONTROL_WIDTH};
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::overlay;
use peel::{DrawEvent, DrawItem, Drawing};

pub(in crate::dock::settings) const SLIDER: Key = "contrast-value";
const RESET: Key = "contrast-reset";
const LEAST: u8 = 50;
const MOST: u8 = 200;
const STEP: u8 = 5;
const HEIGHT: u16 = 21;
const WIDE: u16 = 264;
const NARROW: u16 = 160;
const TRACK: f64 = 6.;
const THUMB: f64 = 16.;
const SIDE: f64 = 1.;

#[derive(Clone)]
pub(crate) enum Event {
    Draw(u16, DrawEvent),
    Reset,
}

fn slide(width: u16, event: DrawEvent) -> Option<Action> {
    match &event {
        DrawEvent::Key {
            primary: false,
            key,
            ..
        } if matches!(
            key.as_str(),
            "left" | "right" | "up" | "down" | "home" | "end"
        ) => {}
        DrawEvent::Press { pan: false, .. }
        | DrawEvent::Drag { .. }
        | DrawEvent::Release { .. }
        | DrawEvent::Cancel => {}
        _ => return None,
    }
    Some(act(Change::Contrast(Event::Draw(width, event))))
}

fn stepped(current: u8, key: &str) -> Option<u8> {
    Some(match key {
        "left" | "down" => ((current - 1) / STEP * STEP).max(LEAST),
        "right" | "up" => (current / STEP * STEP + STEP).min(MOST),
        "home" => LEAST,
        "end" => MOST,
        _ => return None,
    })
}

fn at(x: f64, width: u16) -> Option<u8> {
    let travel = f64::from(width) - 2. * SIDE - THUMB;
    let share = ((x - SIDE - THUMB / 2.) / travel).clamp(0., 1.);
    let steps = (share * f64::from((MOST - LEAST) / STEP)).round();
    x.is_finite()
        .then(|| LEAST + STEP * steps.to_u8_saturating())
}

fn arc(x: f64, y: f64, radius: f64, from: f64) -> impl Iterator<Item = (f64, f64)> {
    (0..=12).map(move |step| {
        let angle = from + f64::from(step) * std::f64::consts::PI / 12.;
        (x + radius * angle.cos(), y + radius * angle.sin())
    })
}

fn capsule(x: f64, width: f64, height: f64, Rgb(r, g, b): Rgb) -> DrawItem {
    use std::f64::consts::FRAC_PI_2;
    let (middle, radius) = (f64::from(HEIGHT) / 2., height / 2.);
    DrawItem::Path {
        points: arc(x + width - radius, middle, radius, -FRAC_PI_2)
            .chain(arc(x + radius, middle, radius, FRAC_PI_2))
            .collect(),
        closed: true,
        fill: Some([r, g, b, 255]),
        stroke: None,
    }
}

fn slider(current: u8, width: u16, surface: Rgb) -> View<Action> {
    let palette = appearance::prose().palette;
    let rail = Rgb::from_hex(palette.surface[3]);
    let length = f64::from(width) - 2. * SIDE;
    let share = f64::from(current.clamp(LEAST, MOST) - LEAST) / f64::from(MOST - LEAST);
    let thumb = share * (length - THUMB);
    let ink = Rgb::from_hex(palette.text[0]);
    let Rgb(r, g, b) = surface;
    let items = [
        capsule(SIDE, length, TRACK, appearance::surface_ring(rail, 10)),
        capsule(SIDE + 1., length - 2., TRACK - 2., rail),
        capsule(
            SIDE,
            thumb + THUMB / 2.,
            TRACK,
            Rgb::from_hex(palette.accent[4]),
        ),
        capsule(
            SIDE + thumb,
            THUMB,
            THUMB,
            overlay(ink, Rgb(0x14, 0x12, 0x10), 60),
        ),
        capsule(SIDE + thumb + 1., THUMB - 2., THUMB - 2., ink),
    ];
    let change: fn(DrawEvent) -> Option<Action> = if width == WIDE {
        |event| slide(WIDE, event)
    } else {
        |event| slide(NARROW, event)
    };
    peel::drawing(
        SLIDER,
        "Contrast",
        Drawing {
            background: [r, g, b, 255],
            items: items.into(),
        },
        change,
    )
    .adjustable_drawing(format!("{current}%"))
    .width(width)
    .height(HEIGHT)
}

pub(in crate::dock::settings) fn percent(key: Key, value: &str, s: &Style) -> View<Action> {
    label(key, value)
        .control_style(ControlStyle {
            text: TextStyle { size: 14, ..s.text },
            line_height: Some(20.),
            centered: true,
            ..Default::default()
        })
        .width(PERCENT)
        .height(20)
}

pub(in crate::dock::settings) const PERCENT: u16 = 48;

pub(in crate::dock::settings) fn reset(
    key: Key,
    name: &str,
    action: Action,
    s: &Style,
) -> View<Action> {
    icon_button(key, (name, icons::ROTATE_CCW), s.icon, action)
}

impl Sidebar {
    pub(in crate::dock::settings) fn contrast_row(&self, s: &Style) -> (View<Action>, u16) {
        let current = self.layout.themes.contrast();
        let width = CONTROL_WIDTH.min(content(s));
        let track = if width == CONTROL_WIDTH { WIDE } else { NARROW };
        let control = row([
            slider(current, track, s.fill),
            percent("contrast-percent", &format!("{current}%"), s),
        ])
        .gap(8)
        .center_items()
        .height(HEIGHT);
        Setting::new(("contrast-label", "contrast-detail"), "Contrast", "")
            .reset((current != 100).then(|| {
                reset(
                    RESET,
                    "Reset contrast to 100%",
                    act(Change::Contrast(Event::Reset)),
                    s,
                )
            }))
            .view(Some(control), (track + 8 + PERCENT, HEIGHT), s)
    }

    pub(super) fn contrast_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let current = self.layout.themes.contrast();
        let sliding = &mut self.dock.settings.sliding;
        let target = match event {
            Event::Reset => Some(100),
            Event::Draw(_, DrawEvent::Key { key, .. }) => stepped(current, &key),
            Event::Draw(width, DrawEvent::Press { x, .. }) => {
                *sliding = true;
                at(x, width)
            }
            Event::Draw(width, DrawEvent::Drag { x, .. }) if *sliding => at(x, width),
            Event::Draw(width, DrawEvent::Release { x, .. }) if *sliding => {
                *sliding = false;
                at(x, width)
            }
            Event::Draw(..) => {
                *sliding = false;
                None
            }
        };
        let Some(target) = target else {
            return;
        };
        self.dock.settings.choosing_theme = None;
        if target != current {
            self.layout.themes.set_contrast(target);
            self.apply_theme(cx);
        }
        cx.focus(SLIDER);
    }
}
