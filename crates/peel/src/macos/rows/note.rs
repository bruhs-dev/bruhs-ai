use super::{style, DOT, LABEL_INSET, NOTE_GAP};
use crate::{Item, TextStyle};

const WIDEST: f64 = 84.;

pub(super) fn shows_dot(item: &Item, available: f64) -> bool {
    item.status.is_some() && item.trailing.is_some() && !item.switch && available >= 64.
}

pub(super) fn title_and_note_widths(item: &Item, available: f64, font: TextStyle) -> (f64, f64) {
    let Some(note) = &item.trailing else {
        return (available, 0.);
    };
    let width = if shows_dot(item, available) {
        DOT + NOTE_GAP
    } else {
        let most = if item.switch {
            (available - WIDEST).max(0.)
        } else {
            (available / 3.).min(WIDEST)
        };
        (style::text_width(note, font).ceil() + 2. * LABEL_INSET).min(most)
    };
    let title = if shows_dot(item, available) {
        available - width
    } else {
        available - width - NOTE_GAP + 2. * LABEL_INSET
    };
    (title.max(0.), width)
}

#[cfg(test)]
mod tests;
