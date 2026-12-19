use crate::theme;
use crate::zoom::px;
use gpui::prelude::*;
use gpui::*;

const WEB_BUTTON_GAP_PX: f32 = 6.0;
pub const WEB_BUTTON_RADIUS_PX: f32 = 8.0;
const WEB_BUTTON_LINE_HEIGHT: f32 = 1.5;
const WEB_BUTTON_DISABLED_OPACITY: f32 = 0.6;
const WEB_BUTTON_OUTLINE_RING_OPACITY: f32 = 0.15;

pub use crate::press::{
    is_activation_key as is_web_button_activation_key, Control, Interactivity as ButtonState,
};

#[derive(Clone, Copy)]
pub enum WebButtonSize {
    Default,
    Small,
    IconDefault,
    IconSmall,
}

impl WebButtonSize {
    /// Minimum height, horizontal padding, vertical padding, and text size in CSS pixels.
    fn metrics(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Default => (theme::CONTROL_PX, 12.0, 5.0, theme::APP_UI_TEXT_SIZE_PX),
            Self::Small => (
                theme::CONTROL_SM_PX,
                8.0,
                4.0,
                theme::APP_SMALL_TEXT_SIZE_PX,
            ),
            Self::IconDefault => (theme::CONTROL_PX, 8.0, 8.0, 14.0),
            Self::IconSmall => (
                theme::CONTROL_SM_PX,
                6.0,
                6.0,
                theme::APP_SMALL_TEXT_SIZE_PX,
            ),
        }
    }
}

#[derive(Clone, Copy)]
pub enum WebButtonVariant {
    Primary,
    /// The accent at a soft fill (`btn-soft`): a secondary action that still
    /// reads as the theme's.
    Soft,
    Ghost,
    Outline,
    Destructive,
    /// Destructive but not the page's main action (`btn-soft-danger`): the
    /// default for delete buttons.
    SoftDanger,
}

/// The ring a soft button draws at rest: its ink at 20% (`--ring-20`).
const WEB_BUTTON_SOFT_RING_OPACITY: f32 = 0.20;

pub fn web_button(
    id: impl Into<ElementId>,
    variant: WebButtonVariant,
    size: WebButtonSize,
    state: ButtonState,
) -> Control {
    let disabled = state == ButtonState::Disabled;
    let (height, padding_x, padding_y, text_size) = size.metrics();
    let font = if matches!(size, WebButtonSize::Small | WebButtonSize::IconSmall) {
        theme::FontFace::Small
    } else {
        theme::FontFace::Interface
    };
    let button = div()
        .id(id)
        .role(Role::Button)
        .when(!disabled, |el| el.tab_index(0))
        .border_1()
        .border_color(gpui::transparent_black())
        // A persimmon ring vanishes on a persimmon button: the web draws its
        // ring outside the button, so the desktop's 1px inner ring turns
        // light on Primary instead.
        .focus_visible(move |el| {
            el.border_color(match variant {
                WebButtonVariant::Primary => theme::rambutan_100(),
                WebButtonVariant::Destructive | WebButtonVariant::SoftDanger => {
                    theme::status_critical()
                }
                _ => theme::persimmon_400(),
            })
        })
        .flex()
        .items_center()
        .justify_center()
        .gap(px(WEB_BUTTON_GAP_PX))
        .font_family(font)
        .font_weight(FontWeight::MEDIUM)
        .rounded(px(WEB_BUTTON_RADIUS_PX))
        .line_height(relative(WEB_BUTTON_LINE_HEIGHT))
        .min_h(px(height))
        .when(
            matches!(size, WebButtonSize::IconDefault | WebButtonSize::IconSmall),
            |el| el.min_w(px(height)),
        )
        .px(px(padding_x))
        .py(px(padding_y))
        .text_size(px(text_size))
        .map(|el| match variant {
            WebButtonVariant::Primary => el
                .border_1()
                .border_color(theme::persimmon_500())
                .bg(theme::persimmon_500())
                .text_color(theme::longan_950())
                .when(!disabled, |el| {
                    // Only the fill changes, so the focus ring keeps the edge.
                    el.hover(|el| el.bg(theme::persimmon_400()))
                        .active(|el| el.bg(theme::accent_fill_active()))
                }),
            WebButtonVariant::Soft => el
                .border_1()
                .border_color(theme::persimmon_400().opacity(WEB_BUTTON_SOFT_RING_OPACITY))
                .bg(theme::accent_soft())
                .text_color(theme::accent_soft_text())
                .when(!disabled, |el| {
                    el.hover(|el| el.bg(theme::accent_soft_hover()))
                }),
            // `fill-hover` is an ink overlay, so the hover shows on a card or
            // a menu as well as on the canvas.
            WebButtonVariant::Ghost => el
                .text_color(theme::rambutan_100())
                .when(!disabled, |el| el.hover(|el| el.bg(theme::fill_hover()))),
            WebButtonVariant::Outline => el
                .border_1()
                .border_color(theme::rambutan_100().opacity(WEB_BUTTON_OUTLINE_RING_OPACITY))
                .bg(hsla(0.0, 0.0, 0.0, 0.0))
                .text_color(theme::rambutan_100())
                .when(!disabled, |el| el.hover(|el| el.bg(theme::fill_hover()))),
            WebButtonVariant::Destructive => el
                .border_1()
                .border_color(theme::lychee_600())
                .bg(theme::lychee_600())
                .text_color(theme::lychee_50())
                .when(!disabled, |el| {
                    el.hover(|el| el.bg(theme::lychee_500()))
                        .active(|el| el.bg(theme::lychee_600()))
                }),
            WebButtonVariant::SoftDanger => el
                .border_1()
                .border_color(theme::status_critical().opacity(WEB_BUTTON_SOFT_RING_OPACITY))
                .bg(theme::danger_soft())
                .text_color(theme::danger_soft_text())
                .when(!disabled, |el| {
                    el.hover(|el| el.bg(theme::danger_soft_hover()))
                }),
        })
        .when(disabled, |el| {
            el.opacity(WEB_BUTTON_DISABLED_OPACITY).cursor_not_allowed()
        })
        .when(!disabled, |el| el.cursor_pointer());
    Control::new(button, state)
}

#[cfg(test)]
mod tests;
