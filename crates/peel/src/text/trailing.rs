/// Where AppKit puts the text after a paragraph's tab, or after the tab that
/// follows a list marker's: at the column's trailing edge, at every width.
/// That text stays whole and moves to the next line when it does not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trailing {
    /// Points between the column's edge and the end of the text.
    pub end: u16,
    /// The width of each space in the text, in points. None keeps the font's.
    pub gap: Option<u16>,
}
