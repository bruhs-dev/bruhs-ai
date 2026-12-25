use super::{DisclosureStyle, Rows};
use crate::Font;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Looks {
    disclosure: Option<DisclosureStyle>,
    title_font: Option<Font>,
}

impl Rows {
    /// Draw section headers made by [`Item::disclosure`](super::Item::disclosure) with this style.
    pub fn with_disclosure_style(mut self, style: DisclosureStyle) -> Self {
        self.looks_mut().disclosure = Some(style);
        self
    }

    /// The header style set by [`Rows::with_disclosure_style`].
    pub fn disclosure_style(&self) -> Option<DisclosureStyle> {
        self.looks.as_ref()?.disclosure
    }

    /// Draw row titles with this face, at the size and color they already have.
    /// AppKit only. Other hosts keep the theme's body face.
    pub fn with_title_font(mut self, font: Font) -> Self {
        self.looks_mut().title_font = Some(font);
        self
    }

    /// The face set by [`Rows::with_title_font`].
    pub fn title_font(&self) -> Option<Font> {
        self.looks.as_ref()?.title_font
    }

    fn looks_mut(&mut self) -> &mut Looks {
        Arc::make_mut(self.looks.get_or_insert_default())
    }
}
