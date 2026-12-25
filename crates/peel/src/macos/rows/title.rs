use crate::{Item, Rgb, Rows, TextStyle};

pub(super) fn title_style(
    rows: &Rows,
    item: &Item,
    body: TextStyle,
    heading_ink: Option<Rgb>,
) -> TextStyle {
    TextStyle {
        font: rows.title_font().unwrap_or(body.font),
        foreground: heading_ink.filter(|_| item.emphasized).or(body.foreground),
        ..body
    }
}

pub(super) fn restyles_every_row(previous: &Rows, next: &Rows) -> bool {
    previous.cell_height().is_some()
        || next.cell_height().is_some()
        || previous.title_font() != next.title_font()
        || previous.check_style != next.check_style
        || previous.buttons() != next.buttons()
        || previous.leading_buttons != next.leading_buttons
}

#[cfg(test)]
mod tests;
