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
