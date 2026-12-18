//! Touch adaptations of the shared controls. Hit areas use platform points,
//! while text, padding and icon sizes follow the user's interface scale.
use crate::{
    button::{web_button, ButtonState, Control, WebButtonSize, WebButtonVariant},
    composer, icons, theme,
    zoom::px as scaled,
};
use gpui::{prelude::*, *};

fn mark(path: &'static str, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(scaled(theme::ICON_PX))
        .flex_none()
        .text_color(color)
}

pub fn icon_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: &'static str,
    variant: WebButtonVariant,
    enabled: bool,
) -> Control {
    sized_button(id, label, icon, variant, enabled, scaled(theme::ICON_PX))
}

/// Circular controls for the phone toolbar and composer. The icon stays
/// separate from the 44pt target even at accessibility text sizes.
pub fn round_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: &'static str,
    variant: WebButtonVariant,
    enabled: bool,
) -> Control {
    sized_button(id, label, icon, variant, enabled, px(21.)).rounded_full()
}

fn sized_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: &'static str,
    variant: WebButtonVariant,
    enabled: bool,
    icon_size: Pixels,
) -> Control {
    let edge = px(theme::TOUCH_TARGET_PT);
    web_button(
        id,
        variant,
        WebButtonSize::IconDefault,
        ButtonState::disabled_if(!enabled),
    )
    .aria_label(label.into())
    .size(edge)
    .min_w(edge)
    .min_h(edge)
    .flex_none()
    .p_0()
    .child(
        mark(
            icon,
            match variant {
                WebButtonVariant::Primary => theme::longan_950(),
                WebButtonVariant::Soft => theme::accent_soft_text(),
                WebButtonVariant::SoftDanger => theme::danger_soft_text(),
                WebButtonVariant::Destructive => theme::lychee_50(),
                _ => theme::rambutan_300(),
            },
        )
        .size(icon_size.min(edge)),
    )
}

/// A touch-sized action for a popover or options tray.
pub fn menu_row(id: &'static str, icon: &'static str, label: &'static str) -> Control {
    Control::new(
        crate::card::menu_row(id, icon, label, ButtonState::Enabled)
            .min_h(px(theme::TOUCH_TARGET_PT)),
        ButtonState::Enabled,
    )
}

fn row(id: impl Into<ElementId>, enabled: bool) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Default,
        ButtonState::disabled_if(!enabled),
    )
    .w_full()
    .min_w_0()
    .flex_none()
    .min_h(px(theme::TOUCH_TARGET_PT))
    .h_auto()
    .px_2()
    .py_2()
    .gap_2()
    .justify_start()
    .whitespace_normal()
}

fn caption(detail: &str) -> Div {
    div()
        .min_w_0()
        .font_family(theme::FontFace::Small)
        .text_size(scaled(theme::APP_SMALL_TEXT_SIZE_PX))
        .text_color(theme::rambutan_400())
        .child(detail.to_owned())
}

/// A navigation row inside a settings or connection card.
pub fn detail_row(
    id: SharedString,
    title: &str,
    detail: &str,
    icon: &'static str,
    enabled: bool,
) -> Control {
    row(id, enabled)
        .aria_label(format!("{title}, {detail}"))
        .child(mark(icon, theme::rambutan_300()))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(caption(detail)),
        )
        .child(mark(icons::CHEVRON_RIGHT, theme::rambutan_400()))
}

/// Shared single or multiple choice row. The label can wrap without reducing
/// the target size or displacing the selected indicator.
pub fn choice_row(
    id: impl Into<ElementId>,
    label: &str,
    detail: &str,
    icon: Option<&'static str>,
    selected: bool,
) -> Control {
    row(id, true)
        .aria_label(label.to_owned())
        .aria_selected(selected)
        .when(selected, |el| el.bg(theme::selection()))
        .when_some(icon, |el, icon| el.child(mark(icon, theme::rambutan_200())))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(div().child(label.to_owned()))
                .when(!detail.is_empty(), |el| el.child(caption(detail))),
        )
        .when(selected, |el| {
            el.child(mark(icons::CHECK, theme::accent_soft_text()))
        })
}

/// Model selector shared by the empty and populated conversation composer.
pub fn model_button(
    id: &'static str,
    label: String,
    name: &str,
    logo: &'static str,
    expanded: bool,
) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Small,
        ButtonState::Enabled,
    )
    .aria_label(label)
    .aria_expanded(expanded)
    .min_h(px(theme::TOUCH_TARGET_PT))
    .min_w(px(theme::TOUCH_TARGET_PT))
    .rounded_full()
    .px_2()
    .gap_1()
    .bg(if expanded {
        theme::selection()
    } else {
        theme::fill()
    })
    .child(mark(logo, theme::rambutan_300()).size(px(theme::ICON_PX)))
    .child(div().min_w_0().truncate().child(name.to_owned()))
}

/// Resting state of the new-thread composer. The editor entity is the
/// same one used by the expanded layout, so it receives focus directly.
pub fn compact_composer(
    field: impl IntoElement,
    attachment: impl IntoElement,
    model: impl IntoElement,
    dictate: impl IntoElement,
) -> Stateful<Div> {
    composer::composer_surface(false)
        .rounded_full()
        .border_color(theme::ring_floating())
        .p(px(5.))
        .flex_row()
        .items_center()
        .child(attachment)
        .child(div().flex_1().min_w_0().child(field))
        .child(model)
        .child(dictate)
}

/// Keep the text field and the compact action strip identical for new threads
/// and replies. Only the model label yields space to the fixed touch targets.
pub fn composer_surface(
    focused: bool,
    field: impl IntoElement,
    attachment: impl IntoElement,
    model: Control,
    options: Option<Control>,
    dictate: impl IntoElement,
    send: impl IntoElement,
) -> Stateful<Div> {
    composer::composer_surface(focused)
        .rounded(px(24.))
        .when(!focused, |el| el.border_color(theme::ring_floating()))
        .child(field)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .px(px(6.))
                .pb(px(6.))
                .child(attachment)
                .child(div().min_w_0().flex_1().flex().child(model))
                .children(options)
                .child(dictate)
                .child(send),
        )
}

#[cfg(test)]
mod tests;
