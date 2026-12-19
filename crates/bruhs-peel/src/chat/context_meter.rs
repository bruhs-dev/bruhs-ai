mod menu;
mod warm;
use crate::{appearance, Action};
use bruhs_models::{logic::context_meter::ContextReading, num::ToIntSaturating};
pub(crate) use menu::{Event, Menu};
use peel::{button, ControlStyle, Rgb, View};

pub(crate) const BOX: u16 = 24;
pub(crate) const RING: u16 = 16;

const BOX_UNITS: f64 = 24.;
const RADIUS: f64 = 9.75;
const STROKE: f64 = 3.;
const TRACK_PERCENT: u8 = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Normal,
    Caution,
    Warning,
}

pub(crate) fn tone(reading: ContextReading) -> Tone {
    if reading.is_warning() {
        Tone::Warning
    } else if reading.is_caution() {
        Tone::Caution
    } else {
        Tone::Normal
    }
}

fn ink(tone: Tone) -> Rgb {
    let palette = appearance::prose().palette;
    match tone {
        Tone::Warning => appearance::fruit(0xf06b65, 0xa03138),
        Tone::Caution => appearance::fruit(bruhs_ui::tokens::DURIAN_300_DARK, 0x705009),
        Tone::Normal => Rgb::from_hex(palette.text[3]),
    }
}

fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub(crate) fn ring_svg(percent: u8, arc: Rgb, track: Rgb) -> String {
    let center = BOX_UNITS / 2.;
    let mut body = format!(
        "<circle cx=\"{center}\" cy=\"{center}\" r=\"{RADIUS}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{STROKE}\"/>",
        hex(track),
        f64::from(TRACK_PERCENT) / 100.
    );
    let fraction = f64::from(percent.min(100)) / 100.;
    if fraction >= 1. {
        body.push_str(&format!(
            "<circle cx=\"{center}\" cy=\"{center}\" r=\"{RADIUS}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{STROKE}\"/>",
            hex(arc)
        ));
    } else if fraction > 0. {
        let angle = (fraction - 0.25) * std::f64::consts::TAU;
        let x = center + RADIUS * angle.cos();
        let y = center + RADIUS * angle.sin();
        let large = u8::from(fraction > 0.5);
        body.push_str(&format!(
            "<path d=\"M {center} {top:.3} A {RADIUS} {RADIUS} 0 {large} 1 {x:.3} {y:.3}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{STROKE}\" stroke-linecap=\"round\"/>",
            hex(arc),
            top = center - RADIUS
        ));
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{BOX_UNITS}\" height=\"{BOX_UNITS}\" viewBox=\"0 0 {BOX_UNITS} {BOX_UNITS}\">{body}</svg>"
    )
}

type DrawnRing = (u8, Rgb, Rgb, &'static [u8]);

fn ring_bytes(percent: u8, tone: Tone) -> &'static [u8] {
    use std::cell::RefCell;
    thread_local! {
        static RINGS: RefCell<Vec<DrawnRing>> = const { RefCell::new(Vec::new()) };
    }
    let arc = ink(tone);
    let track = Rgb::from_hex(appearance::prose().palette.text[4]);
    RINGS.with_borrow_mut(|cache| {
        if let Some(&(.., bytes)) = cache
            .iter()
            .find(|(p, a, t, _)| *p == percent && *a == arc && *t == track)
        {
            return bytes;
        }
        let bytes: &'static [u8] = Box::leak(
            ring_svg(percent, arc, track)
                .into_bytes()
                .into_boxed_slice(),
        );
        cache.push((percent, arc, track, bytes));
        bytes
    })
}

pub(crate) fn ring(reading: ContextReading) -> View<Action> {
    let percent = u8::try_from(reading.percent().round().to_u64_saturating()).unwrap_or(100);
    button("context-ring", "", Action::Context(Event::Toggle))
        .control_style(ControlStyle {
            svg: Some(ring_bytes(percent, tone(reading))),
            svg_size: Some(RING),
            preserve_svg_color: true,
            centered: true,
            accessibility_label: Some(reading.label()),
            ..Default::default()
        })
        .width(BOX)
        .height(BOX)
}

#[cfg(test)]
mod tests;
