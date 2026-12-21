use super::super::{
    edit,
    tests::{choose, press, run, text},
    Edit, Reply as VaultReply, ResultOfCall, Sidebar, VaultHost, VaultListing, VaultRequest,
    LINK as VAULT, SEARCH,
};
use super::*;
use peel::{Control, Session, Shortcut};
use std::sync::{Arc, Mutex};

const CONFIRM: Key = "secret-provider-confirm";
const REMOVE: Key = "secret-provider-remove";
const ADD_VARIABLE: Key = "secret-provider-new-variable";
const CHECK: Key = "secret-provider-check";
const ERROR: Key = "secret-providers-unavailable";
const ADDRESS: &str = "orchard.example.invalid";
const REFERENCE: &str = "op://fixture/orchard/key";

#[derive(Default)]
struct Fixture {
    saved: Mutex<Data>,
    events: Mutex<Vec<&'static str>>,
}
impl Fixture {
    fn events(&self) -> Vec<&'static str> {
        self.events.lock().expect("fixture state").clone()
    }
    fn snapshot(&self) -> Data {
        self.saved.lock().expect("fixture state").clone()
    }
    fn record(&self, op: &'static str) {
        self.events.lock().expect("fixture state").push(op);
    }
}
impl VaultHost for Fixture {
    fn vault(&self, _: &VaultRequest) -> ResultOfCall {
        Ok(VaultReply::Listed(VaultListing::default()))
    }
    fn providers(&self, request: &Request) -> Outcome {
        let mut data = self.snapshot();
        if !matches!(request.op, Op::Load) && data != request.expected {
            return Err(Error::Changed);
        }
        request.validate()?;
        match &request.op {
            Op::Load => return Ok(Reply::Loaded(data)),
            Op::Consumers(_) => {
                return Ok(Reply::Consumers(vec!["Demo generator (API key)".into()]))
            }
            Op::Save(id, s) => {
                self.record("save");
                data.sources.insert(id.clone(), s.clone());
            }
            Op::Remove(id, list) => {
                assert!(list == &["Demo generator (API key)"]);
                self.record("remove");
                data.sources.remove(id);
                data.bindings.retain(|b| &b.source != id);
            }
            Op::Bind(b) => {
                self.record("bind");
                data.bindings
                    .retain(|old| old.variable != b.variable || old.target != b.target);
                data.bindings.push(b.clone());
            }
            Op::Unbind(b) => {
                self.record("unset");
                data.bindings.retain(|old| old != b);
            }
            Op::Check { reference, .. } => {
                self.record("check");
                return if reference == REFERENCE {
                    Ok(Reply::Checked)
                } else {
                    Err(Error::CheckFailed)
                };
            }
        }
        *self.saved.lock().expect("fixture state") = data.clone();
        Ok(Reply::Loaded(data))
    }
}
fn fixture() -> Data {
    Data {
        sources: [
            (
                "first".into(),
                Source {
                    name: "Orchard".into(),
                    account: ADDRESS.into(),
                },
            ),
            (
                "second".into(),
                Source {
                    name: "Garden".into(),
                    account: String::new(),
                },
            ),
        ]
        .into(),
        bindings: vec![Binding {
            source: "first".into(),
            target: "codex".into(),
            variable: "ORCHARD_KEY".into(),
            reference: REFERENCE.into(),
        }],
    }
}
fn open(data: Data) -> (Session<Sidebar>, Arc<Fixture>) {
    let host = Arc::new(Fixture {
        saved: Mutex::new(data),
        ..Default::default()
    });
    let mut app = Sidebar::fixture();
    app.dock.vault.host = Some(host.clone());
    let mut ui = Session::new(app, 710., 680.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, VAULT);
    run(&mut ui);
    press(&mut ui, LINK);
    run(&mut ui);
    (ui, host)
}
fn review_text(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, .. } =
        &ui.node("secret-provider-review").expect("review").control
    else {
        panic!("no review")
    };
    text.text()
}
fn masked(ui: &Session<Sidebar>) {
    for node in ui.nodes() {
        let exposed = |s: &str| s.contains(ADDRESS) || s.contains(REFERENCE);
        let leaked = match &node.control {
            Control::Field { name, value, .. } => exposed(name) || exposed(value),
            Control::Document { text, .. } => exposed(&text.text()),
            Control::List { rows, .. } => rows.items().iter().any(|i| exposed(&i.label)),
            other => exposed(other.name()),
        };
        assert!(
            !leaked,
            "Provider details leaked outside the explicit editor"
        );
    }
}
#[test]
fn settings_vault_provider_creation_validates_account_and_cancel_never_saves() {
    let (mut ui, host) = open(Data::default());
    press(&mut ui, ADD);
    press(&mut ui, SAVE);
    assert!(ui.node(ERROR).is_some());
    text(&mut ui, NAME, "Orchard");
    press(&mut ui, "secret-provider-use-default");
    for value in ["-id", "", "https://example.invalid"] {
        text(&mut ui, ACCOUNT, value);
        press(&mut ui, SAVE);
        assert!(ui.node(ERROR).is_some());
        assert!(ui.node(CONFIRM).is_none());
    }
    text(&mut ui, ACCOUNT, ADDRESS);
    press(&mut ui, SAVE);
    masked(&ui);
    assert_eq!(ui.take_focus(), Some(CANCEL));
    assert!(ui.dismiss_dialog());
    assert!(host.events().is_empty());
    press(&mut ui, SAVE);
    press(&mut ui, CONFIRM);
    run(&mut ui);
    masked(&ui);
    assert_eq!(host.events(), ["save"]);
    press(&mut ui, "secret-provider-reveal");
    assert!(ui.node("secret-provider-address").unwrap().control.name() == ADDRESS);
    assert!(ui.dismiss_dialog());
    choose(&mut ui, LIST, 0);
    masked(&ui);
    press(&mut ui, "secret-provider-edit");
    text(&mut ui, NAME, "Renamed");
    press(&mut ui, SAVE);
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert!(host
        .snapshot()
        .sources
        .values()
        .any(|s| s.name == "Renamed" && s.account == ADDRESS));
}
#[test]
fn settings_vault_provider_switch_clears_reference_and_checks_only_on_request() {
    let (mut ui, host) = open(fixture());
    masked(&ui);
    choose(&mut ui, LIST, 0);
    masked(&ui);
    choose(&mut ui, VARS, 0);
    assert!(ui.node(VARIABLE).is_none());
    assert!(ui.node(TARGET).is_none());
    press(&mut ui, SOURCE);
    choose(&mut ui, OPTIONS, 1);
    masked(&ui);
    press(&mut ui, CHECK);
    assert!(ui.node(ERROR).is_some());
    assert!(host.events().is_empty());
    press(&mut ui, SOURCE);
    choose(&mut ui, OPTIONS, 0);
    press(&mut ui, CHECK);
    run(&mut ui);
    assert!(ui.node("secret-providers-notice").is_some());
    text(&mut ui, FIELD, "op://fixture/other/key");
    assert!(ui.node("secret-providers-notice").is_none());
    press(&mut ui, CHECK);
    run(&mut ui);
    assert!(ui.node(ERROR).is_some());
    press(&mut ui, SAVE);
    assert!(review_text(&ui).contains("Replace"));
    press(&mut ui, CONFIRM);
    run(&mut ui);
    masked(&ui);
    choose(&mut ui, VARS, 0);
    press(&mut ui, "secret-provider-unset");
    assert_eq!(ui.take_focus(), Some(CANCEL));
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert!(host.snapshot().bindings.is_empty());
    assert_eq!(host.events(), ["check", "check", "bind", "unset"]);
}
#[test]
fn settings_vault_provider_variables_use_the_reviewed_acp_instance_and_reject_reserved_names() {
    let (mut ui, host) = open(fixture());
    choose(&mut ui, LIST, 0);
    press(&mut ui, ADD_VARIABLE);
    press(&mut ui, TARGET);
    choose(
        &mut ui,
        OPTIONS,
        AgentProvider::ALL
            .iter()
            .position(|p| *p == AgentProvider::Acp)
            .unwrap(),
    );
    text(&mut ui, FIELD, REFERENCE);
    text(&mut ui, VARIABLE, "EXAMPLE_KEY");
    press(&mut ui, SAVE);
    assert!(ui.node(ERROR).is_some());
    text(&mut ui, "secret-provider-instance", "garden");
    for key in ["PATH", "OP_ACCOUNT", "BRUHS_TEST"] {
        text(&mut ui, VARIABLE, key);
        press(&mut ui, SAVE);
        assert!(ui.node(ERROR).is_some());
    }
    text(&mut ui, VARIABLE, "EXAMPLE_KEY");
    press(&mut ui, SAVE);
    masked(&ui);
    assert!(review_text(&ui).contains("acp/garden"));
    assert!(host.events().is_empty());
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert!(host
        .snapshot()
        .bindings
        .iter()
        .any(|b| b.target == "acp/garden" && b.variable == "EXAMPLE_KEY"));
}
#[test]
fn settings_vault_provider_removal_requires_a_current_review_including_linked_consumers() {
    let (mut ui, host) = open(fixture());
    choose(&mut ui, LIST, 0);
    press(&mut ui, REMOVE);
    run(&mut ui);
    assert_eq!(ui.take_focus(), Some(CANCEL));
    masked(&ui);
    let copy = review_text(&ui);
    assert!(copy.contains("ORCHARD_KEY") && copy.contains("Demo generator"));
    let nonce = ui
        .model()
        .dock
        .settings
        .vault
        .as_ref()
        .unwrap()
        .sources
        .as_ref()
        .unwrap()
        .review
        .as_ref()
        .unwrap()
        .0;
    assert!(ui.dismiss_dialog());
    press(&mut ui, REMOVE);
    run(&mut ui);
    ui.dispatch(event(Event::Confirm(nonce)));
    assert!(ui.node(CONFIRM).is_some());
    host.saved.lock().expect("fixture state").bindings[0].reference =
        "op://fixture/other/key".into();
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert!(ui.node(ERROR).is_some());
    assert!(ui.node(CONFIRM).is_none());
    assert!(host.events().is_empty());
    press(&mut ui, "secret-providers-refresh");
    run(&mut ui);
    choose(&mut ui, LIST, 0);
    press(&mut ui, REMOVE);
    run(&mut ui);
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert_eq!(host.events(), ["remove"]);
    let saved = host.snapshot();
    assert!(saved.sources.len() == 1 && saved.bindings.is_empty());
}

#[test]
fn settings_vault_provider_search_discards_open_fields_and_pending_reviews() {
    let (mut ui, host) = open(fixture());
    choose(&mut ui, LIST, 0);
    choose(&mut ui, VARS, 0);
    ui.dispatch(edit(Edit::Find));
    text(&mut ui, SEARCH, "Secret providers");
    press(&mut ui, SEARCH);
    run(&mut ui);
    assert!(ui.node(LINK).is_some());
    assert!(ui.node(FIELD).is_none());
    masked(&ui);
    press(&mut ui, LINK);
    run(&mut ui);
    choose(&mut ui, LIST, 0);
    press(&mut ui, REMOVE);
    ui.dispatch(edit(Edit::Find));
    run(&mut ui);
    ui.dispatch(edit(Edit::Collapse));
    assert!(ui.node(LINK).is_some());
    assert!(ui.node(CONFIRM).is_none());
    assert!(host.events().is_empty());
    masked(&ui);
}

#[test]
fn settings_vault_provider_list_restores_keyboard_focus_after_the_loading_view() {
    let (mut ui, _) = open(fixture());
    assert!(ui.dismiss_dialog());
    press(&mut ui, LINK);
    ui.take_focus();
    ui.set_focus(Some(SEARCH));
    run(&mut ui);
    assert_eq!(
        ui.take_focus(),
        Some(LIST),
        "The provider list lost keyboard focus during loading"
    );
    choose(&mut ui, LIST, 0);
    press(&mut ui, REMOVE);
    ui.take_focus();
    ui.dispatch(edit(Edit::Find));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    ui.set_focus(Some(SEARCH));
    run(&mut ui);
    assert!(ui.take_focus().is_none());
    assert!(ui.node(CONFIRM).is_none());
}
