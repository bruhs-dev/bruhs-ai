use super::TextSnapshot;
use crate::Rgb;
use std::rc::Rc;

/// Opt-in spacing and fills for a numbered document on AppKit. Other hosts
/// keep their own layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NumberedLook {
    /// Points between a numbered line's first character and its text. The
    /// character moves toward the numbers and the text keeps its place.
    pub marker_gap: f64,
    /// Extend each line's background to both edges of the document.
    pub fill_edges: bool,
    /// Center each row's text in the document's line height, whichever font
    /// draws its characters.
    pub centered: bool,
    /// A one-point line across the document, this many points below its text.
    pub closing_rule: Option<(Rgb, u16)>,
}

impl TextSnapshot {
    /// Change how AppKit draws a document that already has line numbers.
    pub fn with_numbered_look(mut self, look: NumberedLook) -> Self {
        if let Some(numbers) = self.numbers.as_mut().and_then(Rc::get_mut) {
            numbers.look = look;
        }
        self
    }
}
