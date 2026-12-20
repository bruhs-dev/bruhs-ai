use super::{Item, Rows};
use std::sync::Arc;

impl Rows {
    /// Show each row's title as a tooltip while the pointer rests on it,
    /// for rows that draw only an image, such as a rail of icons. AppKit
    /// shows it; other hosts read the title as the row's name.
    pub fn with_tooltips(mut self) -> Self {
        Arc::make_mut(&mut self.data).tooltips = true;
        self
    }

    /// Whether rows show their titles as tooltips. See [`Rows::with_tooltips`].
    pub fn tooltips(&self) -> bool {
        self.data.tooltips
    }
}

impl Item {
    /// Show a row-specific tooltip on AppKit, overriding the list's title tooltip.
    pub fn tooltip(mut self, text: impl Into<Arc<str>>) -> Self {
        self.tooltip = Some(text.into()).filter(|s| !s.is_empty());
        self
    }
}
