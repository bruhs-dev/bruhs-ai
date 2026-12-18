//! The theme's `checkbox` (design.bruhs.dev §10.15): a 16px
//! `role="checkbox"` box, the accent fill (or the caller's color) with a
//! check when checked, the input tone with a ring otherwise, and an optional
//! label beside it that toggles it too.
//!
//! ```ignore
//! Checkbox::new("due")
//!     .label("Due tomorrow")
//!     .checked(due)
//!     .on_click(|checked, _window, _cx| println!("now {checked}"))
//! ```

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{div, svg, App, ClickEvent, ElementId, FontWeight, SharedString, Toggled, Window};

use crate::press::{focusable_control, on_press, Interactivity};
use crate::zoom::px;
use crate::{icons, theme};

const BOX_PX: f32 = 16.0;
/// `rounded-seed`.
const BOX_RADIUS_PX: f32 = 4.0;
/// A sixteenth in from each edge, so the check's tip clears the corner.
const CHECK_PX: f32 = 14.0;
const LABEL_GAP_PX: f32 = 8.0;
const LABEL_TEXT_PX: f32 = 13.0;
const DISABLED_OPACITY: f32 = 0.6;
/// The indeterminate bar's thickness (`0.125rem`).
const MIXED_BAR_PX: f32 = 2.0;

/// Semantic border color for an unchecked checkbox box. Clears the 3:1
/// non-text contrast benchmark across every theme family and surface.
pub(crate) fn unchecked_border_color() -> gpui::Hsla {
    theme::rambutan_500()
}

/// Called with the state a press asks for (the opposite of the current one).
type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A checkbox the caller keeps the state of: it draws `checked` and reports
/// a press through [`Checkbox::on_click`].
#[derive(IntoElement)]
pub struct Checkbox {
    touch_kind: Option<ChoiceKind>,
    id: ElementId,
    debug_selector: Option<SharedString>,
    label: Option<SharedString>,
    aria_label: Option<SharedString>,
    checked: bool,
    indeterminate: bool,
    invalid: bool,
    disabled: bool,
    color: Option<gpui::Hsla>,
    on_click: Option<ChangeHandler>,
}

/// Selection semantics for a full-width, touch-sized choice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChoiceKind {
    Checkbox,
    Radio,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            touch_kind: None,
            debug_selector: None,
            label: None,
            aria_label: None,
            checked: false,
            indeterminate: false,
            invalid: false,
            disabled: false,
            color: None,
            on_click: None,
        }
    }

    /// Optional debug selector attached to the focusable checkbox control.
    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }

    /// Text beside the box, which also names it for assistive tech.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The name assistive tech reads, for a box whose label is drawn
    /// elsewhere.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Some but not all of what it stands for is chosen: the box takes the
    /// fill with a bar in place of the check, and reads as mixed. A press
    /// asks for checked, as a select-all box does.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    /// Make the label and indicator one focusable, full-width touch target.
    pub fn touch_row(mut self, kind: ChoiceKind) -> Self {
        self.touch_kind = Some(kind);
        self
    }

    /// Marks an unchecked box as wrong (`aria-invalid`): its edge turns
    /// `status-critical`.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// The checked fill, for a box that stands for something colored (a
    /// calendar); the accent otherwise.
    pub fn color(mut self, color: gpui::Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `handler` gets the new state when a click, Enter or Space toggles it.
    pub fn on_click(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let mixed = self.indeterminate;
        let filled = checked || mixed;
        let state = Interactivity::disabled_if(self.disabled);
        let radio = self.touch_kind == Some(ChoiceKind::Radio);
        let next = radio || mixed || !checked;
        let fill = self.color.unwrap_or_else(theme::persimmon_500);
        let handler = self.on_click.filter(|_| !self.disabled);
        let label = self
            .aria_label
            .clone()
            .or_else(|| self.label.clone())
            .unwrap_or_default();

        let mut control = focusable_control(
            div()
                .id(self.id.clone())
                .when_some(self.debug_selector, |el, selector| {
                    el.debug_selector(move || selector.to_string())
                }),
            if radio {
                gpui::Role::RadioButton
            } else {
                gpui::Role::CheckBox
            },
            label,
            state,
        )
        .aria_toggled(if mixed {
            Toggled::Mixed
        } else if checked {
            Toggled::True
        } else {
            Toggled::False
        });
        if let Some(handler) = handler.clone() {
            let activate = handler.clone();
            control = on_press(
                control.on_a11y_action(gpui::accesskit::Action::Click, move |_, window, cx| {
                    activate(&next, window, cx)
                }),
                move |window, cx| handler(&next, window, cx),
            );
        }
        let touch = self.touch_kind.is_some();
        let indicator = |el: crate::press::Control| {
            el.flex_none()
                .size(px(BOX_PX))
                .rounded(px(if radio { BOX_PX / 2. } else { BOX_RADIUS_PX }))
                .flex()
                .items_center()
                .justify_center()
                .map(|el| {
                    if filled {
                        el.bg(fill)
                    } else {
                        // Semantic outline keeps unchecked boxes above 3:1 contrast in
                        // both light and dark modes until keyboard focus takes over.
                        el.bg(theme::control_surface())
                            .border_color(if self.invalid {
                                theme::status_critical()
                            } else {
                                unchecked_border_color()
                            })
                            .when(state == Interactivity::Enabled, |el| {
                                el.hover(|el| el.bg(theme::ring_card()))
                            })
                    }
                })
                .when(radio && checked, |el| {
                    el.child(div().size(px(8.)).rounded_full().bg(theme::longan_950()))
                })
                .when(!radio && checked && !mixed, |el| {
                    el.child(
                        svg()
                            .path(icons::CHECK)
                            .size(px(CHECK_PX))
                            .text_color(theme::longan_950()),
                    )
                })
                // The bar is measured from the whole box: half its width, 2px tall.
                .when(mixed, |el| {
                    el.child(
                        div()
                            .w(px(BOX_PX / 2.0))
                            .h(px(MIXED_BAR_PX))
                            .bg(theme::longan_950()),
                    )
                })
                .when(self.disabled, |el| el.opacity(DISABLED_OPACITY))
        };
        let text_label = |text| {
            div()
                .min_w_0()
                .font_family(theme::FontFace::Code)
                .text_size(px(LABEL_TEXT_PX))
                .font_weight(FontWeight::NORMAL)
                .text_color(if self.disabled {
                    theme::rambutan_400()
                } else {
                    theme::rambutan_100()
                })
                .child(text)
        };
        if touch {
            let mark = crate::press::Control::new(
                div()
                    .id("indicator")
                    .border_1()
                    .border_color(gpui::transparent_black()),
                state,
            );
            return control
                .flex()
                .items_center()
                .gap(px(LABEL_GAP_PX))
                .min_h(gpui::px(theme::TOUCH_TARGET_PT))
                .px(px(8.))
                .rounded(px(BOX_RADIUS_PX))
                .child(indicator(mark))
                .children(self.label.map(text_label))
                .into_any_element();
        }
        let check = indicator(control);
        let Some(text) = self.label else {
            return check.into_any_element();
        };
        // Like a `<label>`, the text toggles the box; it takes no focus of its
        // own, so Tab stops on the box only.
        div()
            .id(ElementId::NamedChild(self.id.into(), "label".into()))
            .flex()
            .items_center()
            .gap(px(LABEL_GAP_PX))
            .when(self.disabled, |el| el.cursor_not_allowed())
            .child(check)
            // The theme's `choice`: the words in the body face, and the
            // secondary text color while disabled (the box alone fades).
            .child(text_label(text))
            .when_some(handler, |el, handler| {
                el.cursor_pointer()
                    .on_click(move |event: &ClickEvent, window, cx| {
                        if !event.is_keyboard() {
                            handler(&next, window, cx);
                        }
                    })
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
