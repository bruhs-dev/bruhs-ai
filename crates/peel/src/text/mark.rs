/// An icon AppKit draws before a run's first letter, over its card and any
/// [`LineFill`](super::LineFill) or [`Separator`](super::Separator).
///
/// A run that starts its paragraph needs an inset that leaves room for the
/// icon. Elsewhere the document makes the room itself. A
/// [`TextAction`](super::TextAction) that starts at the run also covers its
/// mark. The mark is not part of the text, so it is never copied or read aloud.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunMark {
    /// Drawn in its own colors.
    pub svg: &'static [u8],
    pub size: u16,
    /// Points between the icon and the text.
    pub gap: u16,
    /// An outline around the icon and the run, like a small button's.
    pub frame: Option<RunFrame>,
}

/// The outline of a [`RunMark`], centered on the run's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunFrame {
    pub border: crate::Rgb,
    pub radius: u16,
    pub height: u16,
    /// Points from the outline's outer edge to the icon, and from the text.
    pub padding: u16,
}
