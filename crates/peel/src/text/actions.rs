use std::ops::Range;

/// A tappable range in a document. IDs belong to the mounted actions, so a
/// delayed tap can never activate the next occupant of a text range. A
/// clone keeps the ID: it is the same action, for a list that grows.
#[derive(Clone)]
pub struct TextAction<A> {
    id: u64,
    pub utf16: Range<usize>,
    pub name: String,
    pub action: A,
    pub button: Option<InlineButton>,
    pub expanded: Option<bool>,
    /// The color of the arrow AppKit draws after an expandable icon row.
    pub arrow: Option<crate::Rgb>,
    /// Some for a choice in a group, with its current selection state.
    pub selected: Option<bool>,
}

/// Position a 44-point-high button at the start of an anchor line.
/// An offset of zero puts it at the chosen edge of the text column.
#[derive(Clone)]
pub struct InlineButton {
    pub trailing: bool,
    pub offset: u16,
    /// None spans the column with equal offsets on both sides.
    pub width: Option<u16>,
    pub style: crate::ControlStyle,
}
impl<A> TextAction<A> {
    pub fn new(utf16: Range<usize>, name: impl Into<String>, action: A) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            utf16,
            name: name.into(),
            action,
            button: None,
            expanded: None,
            arrow: None,
            selected: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn button(mut self, button: InlineButton) -> Self {
        self.button = Some(button);
        self
    }
}
