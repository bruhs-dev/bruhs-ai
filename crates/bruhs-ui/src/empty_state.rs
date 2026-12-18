//! The theme's `empty-state` (components.css "Empty, error and 404 states: a
//! centred column"): a heading, a line under it in the secondary text color
//! at most 45 characters wide, and the actions the caller adds, 8px apart
//! with 64px above and below and 24px at the sides.
//!
//! ```ignore
//! EmptyState::new()
//!     .heading("No tasks yet")
//!     .description("Tasks you or your agents create show here.")
//!     .child(create_button)
//! ```
//!
//! A narrow place (a board column) keeps the column and sets its own
//! padding: the state is [`Styled`], and a later `.py(..)` wins.

use gpui::prelude::*;
use gpui::{div, AnyElement, App, Div, FontWeight, SharedString, StyleRefinement, Window};

use crate::theme;
use crate::zoom::px;

/// Between the heading, the line and the actions (`--spacing(2)`).
pub const EMPTY_STATE_GAP_PX: f32 = crate::tokens::EMPTY_STATE_GAP as f32;
/// Above and below (`--spacing(16)`).
pub const EMPTY_STATE_Y_PX: f32 = crate::tokens::EMPTY_STATE_PADDING_Y as f32;
/// At the sides (`--spacing(6)`).
pub const EMPTY_STATE_X_PX: f32 = 24.0;
/// The line's `max-width: 45ch`: Monaspace's 0.6em advance at 13px.
pub const EMPTY_STATE_TEXT_MAX_PX: f32 = 45.0 * 0.6 * theme::APP_UI_TEXT_SIZE_PX;
/// 13px words on a 20px line, as a field's.
const LINE_PX: f32 = 20.0;

/// A centred heading, a line under it and the caller's actions (its
/// children).
#[derive(IntoElement)]
pub struct EmptyState {
    base: Div,
    accessible_id: Option<gpui::ElementId>,
    image: Option<AnyElement>,
    heading: Option<SharedString>,
    description: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Default for EmptyState {
    fn default() -> Self {
        Self::new()
    }
}

impl EmptyState {
    pub fn new() -> Self {
        Self {
            base: div(),
            accessible_id: None,
            image: None,
            heading: None,
            description: None,
            children: Vec::new(),
        }
    }

    pub fn id(mut self, id: impl Into<gpui::ElementId>) -> Self {
        self.accessible_id = Some(id.into());
        self
    }

    pub fn image(mut self, image: impl IntoElement) -> Self {
        self.image = Some(image.into_any_element());
        self
    }

    /// What is empty, in the text color at weight 500.
    pub fn heading(mut self, heading: impl Into<SharedString>) -> Self {
        self.heading = Some(heading.into());
        self
    }

    /// The line under the heading: why, or what to do next. Empty words
    /// draw nothing.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into()).filter(|line| !line.is_empty());
        self
    }
}

impl Styled for EmptyState {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for EmptyState {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The heading's words.
pub fn empty_state_heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(theme::UI_FONT_FAMILY)
        .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
        .line_height(px(LINE_PX))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::rambutan_100())
        .child(text.into())
}

/// The line under the heading.
pub fn empty_state_description(text: impl Into<SharedString>) -> Div {
    div()
        .max_w(px(EMPTY_STATE_TEXT_MAX_PX))
        .font_family(theme::CODE_FONT_FAMILY)
        .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
        .line_height(px(LINE_PX))
        .text_color(theme::rambutan_400())
        .child(text.into())
}

impl RenderOnce for EmptyState {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The column's own padding goes on first, so a caller's wins.
        let mut base = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(EMPTY_STATE_GAP_PX))
            .px(px(EMPTY_STATE_X_PX))
            .py(px(EMPTY_STATE_Y_PX))
            .text_center();
        let own = self.base.style().clone();
        base.style().refine(&own);
        if let Some(id) = self.accessible_id {
            use gpui::InteractiveElement as _;
            return base
                .id(id)
                .children(self.image)
                .children(self.heading.map(|s| {
                    empty_state_heading(s.clone())
                        .id("heading")
                        .role(gpui::Role::Heading)
                        .aria_label(s)
                }))
                .children(self.description.map(|s| {
                    empty_state_description(s.clone())
                        .id("description")
                        .role(gpui::Role::Label)
                        .aria_label(s)
                }))
                .children(self.children)
                .into_any_element();
        }
        base.children(self.image)
            .children(self.heading.map(empty_state_heading))
            .children(self.description.map(empty_state_description))
            .children(self.children)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
