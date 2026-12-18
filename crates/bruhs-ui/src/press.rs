//! What makes an element a button: it takes focus, shows the focus ring,
//! names itself to assistive tech and acts once per press of the mouse,
//! Enter or Space.
//!
//! gpui clicks a focused element on key **up**, after delivering the key
//! down, so an element that handles Enter/Space in `on_key_down` and also
//! listens to `on_click` acts twice for one keyboard press. [`on_press`]
//! acts on the key down and ignores the keyboard's click.

use std::rc::Rc;

use crate::theme;
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, ElementId, GlobalElementId, InspectorElementId,
    KeyDownEvent, LayoutId, Pixels, Role, Stateful, StyleRefinement, Window,
};

/// Enter and Space press a focused button, like a native `<button>`.
pub fn is_activation_key(key: &str) -> bool {
    matches!(key, "enter" | "space")
}

/// A press handler: called once per mouse click, Enter or Space.
pub type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// `el` acts on a mouse click, Enter or Space, once each. Stops propagation,
/// so a press never also reaches the row or card behind the button.
pub fn on_press<E: StatefulInteractiveElement>(
    el: E,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> E {
    let handler: PressHandler = Rc::new(handler);
    let key = Rc::clone(&handler);
    el.on_click(move |event: &ClickEvent, window, cx| {
        if !event.is_keyboard() {
            cx.stop_propagation();
            handler(window, cx);
        }
    })
    .on_key_down(move |event: &KeyDownEvent, window, cx| {
        if is_activation_key(event.keystroke.key.as_str()) {
            window.prevent_default();
            cx.stop_propagation();
            key(window, cx);
        }
    })
}

/// [`on_press`] for a handler on the view that renders the button.
pub fn on_press_view<V: 'static, E: StatefulInteractiveElement>(
    el: E,
    cx: &Context<'_, V>,
    handler: impl Fn(&mut V, &mut Window, &mut Context<'_, V>) + 'static,
) -> E {
    let view = cx.entity().downgrade();
    on_press(el, move |window, cx| {
        // A press on a view that is gone does nothing.
        let _ = view.update(cx, |this, cx| handler(this, window, cx));
    })
}

/// Attach a view's press handler while building a button.
pub trait Pressable {
    fn activate<V: 'static>(
        self,
        cx: &Context<'_, V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<'_, V>) + 'static,
    ) -> Self;
}

impl<E: StatefulInteractiveElement> Pressable for E {
    fn activate<V: 'static>(
        self,
        cx: &Context<'_, V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<'_, V>) + 'static,
    ) -> Self {
        on_press_view(self, cx, handler)
    }
}

/// The border color for a keyboard-focused control with an existing border.
pub fn focus_ring(style: StyleRefinement) -> StyleRefinement {
    style.border_color(theme::persimmon_400())
}

/// Whether a control takes presses, focus and hover styling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interactivity {
    Enabled,
    Disabled,
}

impl Interactivity {
    pub fn disabled_if(disabled: bool) -> Self {
        if disabled {
            Self::Disabled
        } else {
            Self::Enabled
        }
    }
}

/// The accessible, focusable shell of a custom control: `role`, a name, a
/// Tab stop and the persimmon focus ring on a transparent 1px border. Style
/// and children are the caller's. Disabled, it leaves the Tab order and
/// reads as disabled ("dimmed" in VoiceOver).
pub fn focusable_control(
    el: Stateful<Div>,
    role: Role,
    label: impl Into<gpui::SharedString>,
    state: Interactivity,
) -> Control {
    let enabled = state == Interactivity::Enabled;
    Control::new(
        el.role(role)
            .aria_label(label.into())
            .when(enabled, |el| el.tab_index(0).cursor_pointer())
            .when(!enabled, |el| el.cursor_not_allowed())
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(focus_ring),
        state,
    )
}

/// A control that tells assistive tech when it is disabled. gpui's div has
/// no disabled setter (zed d2a4fb6 never calls accesskit's `set_disabled`),
/// so this wraps the element, passes everything through, and marks its
/// accessibility node. It builds like the element it wraps.
pub struct Control<E = Stateful<Div>> {
    element: E,
    disabled: bool,
}

impl<E> Control<E> {
    pub fn new(element: E, state: Interactivity) -> Self {
        Self {
            element,
            disabled: state == Interactivity::Disabled,
        }
    }

    /// Whether assistive tech hears that the control is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }
}

impl<E: Element> IntoElement for Control<E> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<E: Element> Element for Control<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.element.id()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.element.source_location()
    }

    fn a11y_role(&self) -> Option<Role> {
        self.element.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.element.write_a11y_info(node);
        if self.disabled {
            node.set_disabled();
            // Nothing to press: gpui offers Click and Focus for any element
            // with a click listener or a focus handle.
            node.remove_action(gpui::accesskit::Action::Click);
            node.remove_action(gpui::accesskit::Action::Focus);
        }
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui::A11ySubtreeBuilder<'_>,
    ) {
        self.element.a11y_synthetic_children(prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.element.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.element
            .prepaint(id, inspector_id, bounds, request_layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.element.paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

impl<E: Styled> Styled for Control<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E: InteractiveElement> InteractiveElement for Control<E> {
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.element.interactivity()
    }
}

impl<E: StatefulInteractiveElement> StatefulInteractiveElement for Control<E> {}

impl<E: ParentElement> ParentElement for Control<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.element.extend(elements);
    }
}

#[cfg(test)]
mod control_tests;

#[cfg(test)]
mod tests;
