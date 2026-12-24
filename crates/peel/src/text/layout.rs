use super::{DocumentId, TextSnapshot};
use std::rc::Rc;

/// How AppKit lays out one document. Other hosts and other documents keep
/// their usual layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentLayout {
    /// Break a line before a word whose following space does not fit, instead
    /// of letting that space hang past the edge.
    pub spaces_take_room: bool,
    /// Points of space above the first line, in addition to the text padding.
    /// The space scrolls away with the text.
    pub top: u16,
    /// Points of space below the last line, in addition to the text padding.
    /// One more point is added when `top` and `bottom` differ by an odd amount.
    pub bottom: u16,
}

impl DocumentId {
    pub fn with_layout(layout: DocumentLayout) -> Self {
        Self(Rc::new(layout))
    }
}

impl TextSnapshot {
    pub fn layout(&self) -> DocumentLayout {
        *self.data.borrow().identity.0
    }
}
