use super::{style, DOT, LABEL_INSET, NOTE_GAP};
use crate::{Item, TextStyle};

const WIDEST: f64 = 84.;

pub(super) fn shows_dot(item: &Item, available: f64) -> bool {
    item.status.is_some() && item.trailing.is_some() && !item.switch && available >= 64.
}

/// Widths of the title's label and of the note or status dot after it, in a row
/// with `available` points for both.
pub(super) fn columns(item: &Item, available: f64, font: TextStyle) -> (f64, f64) {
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
    // A note's label holds an inset on both sides of its text; a dot's width
    // already holds the gap.
    let title = if shows_dot(item, available) {
        available - width
    } else {
        available - width - NOTE_GAP + 2. * LABEL_INSET
    };
    (title.max(0.), width)
}

#[cfg(test)]
mod tests;
