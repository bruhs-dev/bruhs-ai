/// Padding for each side of a paragraph's
/// [`Background`](super::TextDecoration::Background) card on AppKit, in
/// points. It replaces the card's `padding_x` and `padding_y`, so text with a
/// hanging sign column can still run to the usual distance from the right
/// edge. Every paragraph in one card needs the same value. Other hosts keep
/// the card's own padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPadding {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}
