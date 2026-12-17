//! Prompt surface, field and provider marks shared by desktop and the companion.
use crate::{
    input::{Textarea, TextareaState},
    press::{focusable_control, Control, Interactivity},
    theme,
    tooltip::Tooltip,
    zoom::px,
};
use bruhs_models::agent::AgentProvider;
use bruhs_models::logic::context_meter::ContextReading;
use gpui::{prelude::*, *};

pub const CHAT_COMPOSER_RADIUS_PX: f32 = crate::tokens::CHAT_COMPOSER_RADIUS as f32;
pub const CHAT_COMPOSER_RING_OPACITY: f32 = crate::tokens::CHAT_COMPOSER_RING_PERCENT as f32 / 100.;
/// Web `focus-within:inset-ring-persimmon-400/50` on the composer surface.
pub const CHAT_COMPOSER_FOCUS_RING_OPACITY: f32 = 0.50;
pub const CHAT_COMPOSER_INPUT_INSET_PX: f32 = crate::tokens::CHAT_COMPOSER_INPUT_INSET as f32;
const CHAT_COMPOSER_INPUT_BOTTOM_PADDING_PX: f32 = 2.0;
/// The composer surface's border. The web rings it with an inset ring, which
/// takes no space, so the field's padding gives this back.
const CHAT_COMPOSER_SURFACE_BORDER_PX: f32 = 1.0;
pub const SEND_BUTTON_DISABLED_OPACITY: f32 = 0.30;

const CHIP_TEXT_SIZE_PX: f32 = 12.;

/// Footer controls sit beside Send. Context controls fit in the narrower
/// strip above the draft. The caller supplies the content and press action.
#[derive(Clone, Copy)]
pub enum ComposerChip {
    Footer,
    Context,
}

impl ComposerChip {
    /// Use the same full name for the tooltip and assistive technology even
    /// when the visible label is truncated or replaced by an icon.
    pub fn button(self, id: &'static str, label: impl Into<SharedString>) -> Control {
        let label = label.into();
        let (height, padding, radius, ink, hover) = match self {
            Self::Footer => (
                theme::CONTROL_PX,
                theme::FIELD_PADDING_X_PX,
                8.,
                theme::rambutan_400(),
                theme::rambutan_100(),
            ),
            Self::Context => (
                theme::CONTROL_XS_PX,
                6.,
                4.,
                theme::rambutan_500(),
                theme::rambutan_200(),
            ),
        };
        focusable_control(
            div().id(id).debug_selector(move || id.to_owned()),
            Role::Button,
            label.clone(),
            Interactivity::Enabled,
        )
        .h(px(height))
        .min_w_0()
        .px(px(padding))
        .rounded(px(radius))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(CHIP_TEXT_SIZE_PX))
        .font_family(theme::UI_SMALL_FONT_FAMILY)
        .text_color(ink)
        .hover(move |el| el.bg(theme::fill_hover()).text_color(hover))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
    }
}

pub fn composer_surface(focused: bool) -> Stateful<Div> {
    div()
        .id("composer-surface")
        .relative()
        .w_full()
        .rounded(px(CHAT_COMPOSER_RADIUS_PX))
        .bg(theme::glass_surface(theme::longan_900()))
        .border_1()
        .map(|el| {
            if focused {
                el.border_color(theme::persimmon_400().opacity(CHAT_COMPOSER_FOCUS_RING_OPACITY))
            } else {
                el.border_color(gpui::white().opacity(CHAT_COMPOSER_RING_OPACITY))
            }
        })
        .flex()
        .flex_col()
}

pub fn composer_textarea(input: &Entity<TextareaState>, label: &'static str) -> Textarea {
    let inset = px(CHAT_COMPOSER_INPUT_INSET_PX - CHAT_COMPOSER_SURFACE_BORDER_PX);
    Textarea::new(input)
        .aria_label(label)
        .appearance(false)
        // Web `px-3.5 pt-3.5 pb-0.5`. Padding scrolls with the text.
        .editor_padding(Edges {
            top: inset,
            right: inset,
            bottom: px(CHAT_COMPOSER_INPUT_BOTTOM_PADDING_PX),
            left: inset,
        })
        .bordered(false)
        .focus_bordered(false)
        .font_family(theme::FontFace::Prompt)
        .text_size(px(theme::APP_INPUT_TEXT_SIZE_PX))
}

pub fn provider_logo_path(provider: AgentProvider) -> &'static str {
    match provider {
        AgentProvider::Claude => "logos/claude.svg",
        AgentProvider::Codex => "logos/openai.svg",
        AgentProvider::Cursor => "logos/cursor.svg",
        AgentProvider::Antigravity => "logos/antigravity.svg",
        AgentProvider::Grok => "logos/grok.svg",
        AgentProvider::OpenCode => "logos/opencode.svg",
        AgentProvider::Acp => crate::icons::BOT,
    }
}

const CONTEXT_RING_BOX_UNITS: f32 = 24.0;
const CONTEXT_RING_RADIUS_UNITS: f32 = 9.75;
const CONTEXT_RING_STROKE_UNITS: f32 = 3.0;
/// Web's track: rambutan-500 at a quarter.
const CONTEXT_RING_TRACK_OPACITY: f32 = 0.25;

pub fn context_ring(reading: ContextReading, ring_px: f32) -> impl IntoElement {
    use bruhs_models::num::ToFloatLossy;
    let fraction = (reading.percent() / 100.0).to_f32_lossy();
    let color = if reading.is_warning() {
        theme::lychee_400()
    } else if reading.is_caution() {
        theme::durian_300()
    } else {
        theme::rambutan_400()
    };
    let track = theme::rambutan_500().opacity(CONTEXT_RING_TRACK_OPACITY);
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds, (), window, _cx| {
            // Window points per ring unit: the painted box already carries the
            // zoom, so these lengths must not be zoomed again.
            let scale = f32::from(bounds.size.width) / CONTEXT_RING_BOX_UNITS;
            let radius = crate::zoom::window_px(CONTEXT_RING_RADIUS_UNITS * scale);
            let stroke = crate::zoom::window_px(CONTEXT_RING_STROKE_UNITS * scale);
            let center = bounds.center();
            let at = |turn: f32| {
                let angle = (turn - 0.25) * std::f32::consts::TAU;
                point(
                    center.x + radius * angle.cos(),
                    center.y + radius * angle.sin(),
                )
            };
            // Two half arcs: one arc cannot end where it starts.
            let arc = |to: f32| {
                let mut path = PathBuilder::stroke(stroke);
                path.move_to(at(0.0));
                path.arc_to(point(radius, radius), px(0.0), false, true, at(to / 2.0));
                path.arc_to(point(radius, radius), px(0.0), false, true, at(to));
                path.build().ok()
            };
            if let Some(path) = arc(1.0) {
                window.paint_path(path, track);
            }
            if fraction <= 0.0 {
                return;
            }
            if let Some(path) = arc(fraction) {
                window.paint_path(path, color);
            }
            // Web's round line caps, as dots at both ends.
            let cap_radius = stroke / 2.0;
            for turn in [0.0, fraction] {
                let end = at(turn);
                let mut cap = PathBuilder::fill();
                cap.move_to(point(end.x - cap_radius, end.y));
                cap.arc_to(
                    point(cap_radius, cap_radius),
                    px(0.0),
                    false,
                    true,
                    point(end.x + cap_radius, end.y),
                );
                cap.arc_to(
                    point(cap_radius, cap_radius),
                    px(0.0),
                    false,
                    true,
                    point(end.x - cap_radius, end.y),
                );
                if let Ok(path) = cap.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(ring_px))
}

#[cfg(test)]
mod tests {
    use super::ComposerChip;
    use gpui::{accesskit::Node, Element, Role, StatefulInteractiveElement};

    #[test]
    fn composer_chips_keep_their_full_names_and_menu_state() {
        for (chip, name, open) in [
            (ComposerChip::Footer, "Change reasoning effort, High", true),
            (
                ComposerChip::Context,
                "Switch branch, feature/sidebar",
                false,
            ),
        ] {
            let button = chip.button("chip", name).aria_expanded(open);
            assert_eq!(button.a11y_role(), Some(Role::Button));
            let mut node = Node::new(Role::Button);
            button.write_a11y_info(&mut node);
            assert_eq!(node.label(), Some(name));
            assert_eq!(node.is_expanded(), Some(open));
        }
    }
}
