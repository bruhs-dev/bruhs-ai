/// A band of color behind one paragraph, from side to side of its
/// [`Background`](super::TextDecoration::Background) card on AppKit.
///
/// It covers the paragraph's lines, wrapped or empty, and runs `above` and
/// `below` points past them. Give neighbors whose `before` and `after` equal
/// these values and their bands meet. The card's border and rounded corners
/// stay on top, as do separators, selection and text. A paragraph without a
/// card draws no band. The band is not part of the text and takes no clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineFill {
    pub color: crate::Rgb,
    pub above: u8,
    pub below: u8,
}
