use crate::{button, column, label, row, secure_input, App, Context, Role, SecretText, Session};

#[derive(Default)]
struct Card {
    pressed: bool,
    shown: bool,
    error: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Toggle,
    Reveal,
    Value(SecretText),
}

impl App for Card {
    type Action = Action;
    fn view(&self) -> crate::View<Action> {
        let mut items = vec![
            row([
                secure_input("value", "Enter privately", 0, Action::Value).show_secret(self.shown),
                button(
                    "reveal",
                    if self.shown { "Hide" } else { "Show" },
                    Action::Reveal,
                ),
            ])
            .height(32),
            button("keep", "Keep full thread", Action::Toggle)
                .toggled(self.pressed)
                .height(32),
        ];
        if self.error {
            items.push(
                column([label("error", "Enter a credential to continue.").height(19)])
                    .alert("error-alert", "Enter a credential to continue.")
                    .height(19),
            );
        }
        column([column(items)
            .gap(8)
            .padding(12)
            .accessibility_group("card", "Private credential request")
            .height(180)])
    }
    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        match action {
            Action::Toggle => self.pressed = !self.pressed,
            Action::Reveal => self.shown = !self.shown,
            Action::Value(_) => self.error = true,
        }
    }
}

#[test]
fn a_group_node_sits_behind_its_controls_and_names_their_group() {
    let ui = Session::new(Card::default(), 300., 300.);
    let keys: Vec<_> = ui.nodes().iter().map(|node| node.key).collect();
    assert_eq!(keys, ["card", "value", "reveal", "keep"]);
    let card = ui.node("card").unwrap();
    assert_eq!(card.control.role(), Role::Group);
    assert_eq!(card.control.name(), "Private credential request");
    assert!(!card.control.group().unwrap().alert);
    assert_eq!(card.group, None);
    assert_eq!(card.bounds.height, 180.);
    for key in ["value", "reveal", "keep"] {
        let node = ui.node(key).unwrap();
        assert_eq!(node.group, Some("card"), "{key}");
        assert!(card.bounds.contains(node.bounds.x, node.bounds.y), "{key}");
    }
}

#[test]
fn an_alert_nests_inside_its_group() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    assert!(ui.input("value", crate::Input::Secret(SecretText::from("x"))));
    let alert = ui.node("error-alert").unwrap();
    assert!(alert.control.group().unwrap().alert);
    assert_eq!(alert.group, Some("card"));
    assert_eq!(ui.node("error").unwrap().group, Some("error-alert"));
}

#[test]
fn a_toggle_reports_its_pressed_state_and_presses_like_a_button() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    let keep = ui.node("keep").unwrap();
    assert_eq!(keep.control.toggled(), Some(false));
    assert_eq!(keep.control.role(), Role::Button);
    let before = keep.presentation_revision;
    assert_eq!(ui.node("reveal").unwrap().control.toggled(), None);
    assert!(ui.input("keep", crate::Input::Activate));
    let keep = ui.node("keep").unwrap();
    assert_eq!(keep.control.toggled(), Some(true));
    assert_ne!(keep.presentation_revision, before);
}

#[test]
fn show_secret_changes_the_mask_without_carrying_the_value() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    let field = ui.node("value").unwrap();
    assert!(field.control.is_secure());
    assert!(!field.control.secure_shown());
    assert!(ui.input("reveal", crate::Input::Activate));
    let field = ui.node("value").unwrap();
    assert!(field.control.is_secure());
    assert!(field.control.secure_shown());
    assert_eq!(field.control.secure_clear(), Some(0));
    let crate::Control::Field { value, .. } = &field.control else {
        panic!("field")
    };
    assert!(value.is_empty());
}
