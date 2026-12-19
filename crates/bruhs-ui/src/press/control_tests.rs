use super::{focusable_control, Interactivity};
use crate::button::{web_button, WebButtonSize, WebButtonVariant};
use ::core::prelude::v1::test;
use gpui::accesskit::{Action, Node};
use gpui::{div, Element, InteractiveElement, Role, StatefulInteractiveElement};

fn node(control: &impl Element) -> Node {
    let mut node = Node::new(control.a11y_role().expect("a control has a role"));
    control.write_a11y_info(&mut node);
    node
}

#[test]
fn a_disabled_button_reads_as_disabled_with_nothing_to_press() {
    for (state, disabled) in [
        (Interactivity::Enabled, false),
        (Interactivity::Disabled, true),
    ] {
        let button = web_button(
            "log-reply",
            WebButtonVariant::Primary,
            WebButtonSize::Default,
            state,
        )
        .aria_label("Log reply")
        .on_click(|_, _, _| {});
        let node = node(&button);
        assert_eq!(node.is_disabled(), disabled, "{state:?}");
        assert_eq!(node.label(), Some("Log reply"));
        assert_eq!(node.supports_action(Action::Click), !disabled, "{state:?}");
    }
}

#[test]
fn a_disabled_custom_control_reads_as_disabled() {
    let control = focusable_control(
        div().id("switch"),
        Role::Switch,
        "Quiet hours",
        Interactivity::Disabled,
    );
    let node = node(&control);
    assert!(node.is_disabled());
    assert_eq!(node.role(), Role::Switch);
}
