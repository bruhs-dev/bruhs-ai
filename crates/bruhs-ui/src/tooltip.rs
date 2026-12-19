//! The tooltip a hovered element shows: the web's `Tooltip` bubble
//! (`rounded-grape bg-surface-floating inset-ring-white/15 px-2 py-1
//! text-label-sm text-rambutan-100`), with no shadow.
//!
//! ```ignore
//! div().id("save").tooltip(|window, cx| Tooltip::new("Save").build(window, cx))
//! ```

use gpui::prelude::*;
use gpui::{div, AnyView, App, Context, FontWeight, Render, SharedString, Window};

use crate::theme;
use crate::zoom::px;

const RADIUS_PX: f32 = 8.0;
const X_PADDING_PX: f32 = 8.0;
const Y_PADDING_PX: f32 = 4.0;
const TEXT_SIZE_PX: f32 = 12.0;
/// Clear of the pointer, which gpui places the tooltip beside.
const OFFSET_PX: f32 = 12.0;
/// Maximum tooltip bubble width before wrapping to additional lines.
const MAX_WIDTH_PX: f32 = 320.0;
/// Floor width so ultra-narrow viewports still render legible wrapped text.
const MIN_WIDTH_PX: f32 = 120.0;
/// Between the text and its shortcut's caps.
const SHORTCUT_GAP_PX: f32 = 8.0;

/// A text tooltip that stays single-line for short labels and wraps cleanly
/// within narrow windows or elevated zoom levels.
pub struct Tooltip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    /// Text that ends in a shortcut in brackets, `Toggle sidebar (⌘B)`,
    /// shows the shortcut as keycaps after the text.
    pub fn new(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        if let Some((label, keys)) = text
            .strip_suffix(')')
            .and_then(|rest| rest.rsplit_once(" ("))
            .filter(|(label, keys)| !label.is_empty() && crate::kbd::is_shortcut(keys))
        {
            return Self {
                text: label.to_owned().into(),
                shortcut: Some(keys.to_owned().into()),
            };
        }
        Self {
            text,
            shortcut: None,
        }
    }

    /// Show `keys` as keycaps after the text.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// The view gpui's `.tooltip(..)` builder returns.
    pub fn build(self, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| self).into()
    }

    /// The text it shows.
    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// The shortcut it shows as keycaps after the text.
    pub fn keys(&self) -> Option<&SharedString> {
        self.shortcut.as_ref()
    }

    /// The shared bubble for a tooltip positioned by its trigger.
    pub fn bubble(&self, window: &Window) -> impl IntoElement {
        div()
            .id("tooltip")
            .debug_selector(|| "tooltip-bubble".to_owned())
            .role(gpui::Role::Tooltip)
            .max_w(Self::max_bubble_width(window.viewport_size().width))
            .rounded(px(RADIUS_PX))
            .bg(theme::surface_floating())
            .border_1()
            .border_color(theme::ring_floating())
            .px(px(X_PADDING_PX))
            .py(px(Y_PADDING_PX))
            .font_family(theme::FontFace::Small)
            .text_size(px(TEXT_SIZE_PX))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::rambutan_100())
            .whitespace_normal()
            .map(|bubble| match &self.shortcut {
                Some(keys) => bubble
                    .flex()
                    .items_center()
                    .gap(px(SHORTCUT_GAP_PX))
                    .child(div().min_w_0().child(self.text.clone()))
                    .child(crate::kbd::shortcut(keys)),
                None => bubble.child(self.text.clone()),
            })
    }

    fn max_bubble_width(viewport_width: gpui::Pixels) -> gpui::Pixels {
        let available = (viewport_width - px(OFFSET_PX * 2.0)).max(px(MIN_WIDTH_PX));
        available.min(px(MAX_WIDTH_PX))
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        // The margin sits on an outer box so the bubble keeps its own size.
        div().p(px(OFFSET_PX)).child(self.bubble(window))
    }
}

#[cfg(test)]
mod tests;
