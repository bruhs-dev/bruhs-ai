//! The theme's `text-eyebrow` (base.css "Eyebrow: small uppercase label
//! above a heading or group"): 11px Argon at weight 500, uppercase, in the
//! tertiary text color (`text-fg-tertiary`, as the theme's own pages set it).
//!
//! gpui has no `letter-spacing`, so the theme's `0.08em` tracking is drawn
//! with the small label face ([`theme::FontFace::Small`], the tracked
//! Argon instance 4% wider), the closest the desktop has. Eyebrows stay the
//! one place words are uppercase; everything else is sentence case.
//!
//! ```ignore
//! div().child(eyebrow("Briefing")).child(heading)
//! ```

use gpui::prelude::*;
use gpui::{div, Div, FontWeight, SharedString};

use crate::theme;
use crate::zoom::px;

/// The eyebrow's words (`font-size: 0.6875rem`).
pub const EYEBROW_TEXT_PX: f32 = 11.0;
/// The theme's `line-height: 1.5` at 11px, rounded to a whole pixel.
pub const EYEBROW_LINE_PX: f32 = 16.0;

/// The words as an eyebrow shows them: uppercase (`text-transform`).
pub fn eyebrow_text(text: &str) -> String {
    text.to_uppercase()
}

/// A small uppercase label above a heading or a group.
pub fn eyebrow(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .min_w_0()
        .font_family(theme::FontFace::Small)
        .text_size(px(EYEBROW_TEXT_PX))
        .line_height(px(EYEBROW_LINE_PX))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::rambutan_500())
        .child(eyebrow_text(&text))
}

#[cfg(test)]
mod tests;
