use super::*;
use crate::{button, column, input, App, Context, Input, Session};

const CANARY: &str = "PRIVATE_SECURE_FIELD_CANARY";

#[derive(Default)]
struct Form {
    value: SecretText,
    clear: u64,
    plain: String,
    used: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Secret(SecretText),
    Plain(String),
    Use,
}

impl App for Form {
    type Action = Action;
    fn view(&self) -> crate::View<Action> {
        column([
            secure_input("credential", "Enter privately", self.clear, Action::Secret),
            input("note", "Note", self.plain.clone(), Action::Plain),
            button("use", "Use once", Action::Use),
        ])
    }
    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        match action {
            Action::Secret(value) => self.value = value,
            Action::Plain(value) => self.plain = value,
            Action::Use => {
                let value = std::mem::take(&mut self.value);
                self.used.push(value.into_unprotected());
                self.clear += 1;
            }
        }
    }
}

fn shown(ui: &Session<Form>) -> String {
    ui.nodes()
        .iter()
        .map(|node| {
            let value = match &node.control {
                Control::Field { value, .. } => value.as_str(),
                _ => "",
            };
            format!(
                "{} {} {:?} {value}",
                node.control.name(),
                node.control.accessibility_label().unwrap_or_default(),
                node.control.role(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn secure_input_keeps_its_value_out_of_the_view_and_hands_it_over_once() {
    let mut ui = Session::new(Form::default(), 300., 200.);
    let field = ui.node("credential").unwrap();
    assert!(field.control.is_secure());
    assert_eq!(field.control.secure_clear(), Some(0));
    assert_eq!(field.control.role(), crate::Role::Field);
    assert!(!ui.node("note").unwrap().control.is_secure());

    assert!(ui.input("credential", Input::Secret(SecretText::from(CANARY))));
    assert_eq!(ui.model().value.expose(), CANARY);
    assert!(!shown(&ui).contains(CANARY));
    assert!(!format!("{:?}", ui.model().value).contains(CANARY));
    assert!(!format!("{:?}", Input::Secret(SecretText::from(CANARY))).contains(CANARY));

    assert!(ui.input("use", Input::Activate));
    assert_eq!(ui.model().used, [CANARY]);
    assert!(ui.model().value.is_empty());
    assert_eq!(
        ui.node("credential").unwrap().control.secure_clear(),
        Some(1)
    );
    assert!(ui.input("use", Input::Activate));
    assert_eq!(ui.model().used, [CANARY, ""]);
}

#[test]
fn secure_and_plain_fields_refuse_each_others_edits() {
    let mut ui = Session::new(Form::default(), 300., 200.);
    assert!(!ui.input("credential", Input::Edit(CANARY.into())));
    assert!(ui.model().value.is_empty());
    assert!(!ui.input("note", Input::Secret(SecretText::from(CANARY))));
    assert!(ui.model().plain.is_empty());
    assert!(ui.input("note", Input::Edit("shown".into())));
    assert_eq!(ui.model().plain, "shown");
}

#[test]
fn wiping_overwrites_the_whole_allocation() {
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(CANARY.as_bytes());
    zero(&mut bytes);
    assert!(bytes.len() >= 64);
    assert!(bytes.iter().all(|byte| *byte == 0));
    let mut text = String::from(CANARY);
    wipe(&mut text);
    assert!(text.is_empty());
    assert_eq!(SecretText::from(CANARY).into_unprotected(), CANARY);
}
