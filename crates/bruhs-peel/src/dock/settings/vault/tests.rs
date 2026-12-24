use super::*;
use bruhs_models::secrets::SavedCredentialState;
use model::{
    CredentialScope as Scope, LoginFields, LoginInput, LoginMeta, TotpInput, VaultBruh,
    VaultKind as Kind, VaultSecretInput as Secret,
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

const CANARY: &str = "synthetic entry for test";

#[derive(Default)]
struct Fixture {
    data: Mutex<VaultListing>,
    events: Mutex<Vec<&'static str>>,
    error: Mutex<Option<VaultProblem>>,
}
impl Fixture {
    fn record(&self, verb: &'static str) {
        self.events.lock().expect("event log").push(verb);
    }
    fn events(&self) -> Vec<&'static str> {
        self.events.lock().expect("event log").clone()
    }
    fn current(&self) -> VaultListing {
        self.data.lock().expect("test listing").clone()
    }
}
fn entry() -> VaultEntry {
    VaultEntry {
        id: "orchard".into(),
        name: "Garden".into(),
        scope: Scope::Project {
            path: "/synthetic".into(),
        },
        kind: Kind::Login(LoginMeta {
            url: "https://garden.example.invalid/".into(),
            fields: LoginFields::Saved {
                username: "".into(),
                totp: true,
            },
        }),
        state: SavedCredentialState::Saved,
        attention: None,
    }
}
impl VaultHost for Fixture {
    fn vault(&self, request: &VaultRequest) -> ResultOfCall {
        if let Some(problem) = self.error.lock().expect("error").take() {
            return Err(problem);
        }
        let data = self.current();
        request.verify(&data)?;
        match &request.operation {
            Op::List => Ok(Reply::Listed(data)),
            Op::Check(_) => {
                self.record("check");
                Ok(Reply::Checked(true))
            }
            Op::Create(body) => {
                let verb = match &body.secret {
                    Secret::Value { value } => {
                        assert!(value.as_deref() == Some(CANARY));
                        "key"
                    }
                    Secret::Login {
                        fields: LoginInput::Saved { password, .. },
                        ..
                    } => {
                        assert!(password.as_deref() == Some(CANARY));
                        assert!(
                            matches!(&body.scope,Scope::Bruh{agent_id} if agent_id=="test-bruh")
                        );
                        "login"
                    }
                    Secret::OnePassword { .. } => "one_password",
                    Secret::Bitwarden { .. } => "bitwarden",
                    _ => unreachable!(),
                };
                self.record(verb);
                let mut row = entry();
                row.name.clone_from(&body.name);
                row.scope = body.scope.clone();
                row.kind = body.secret.kind_meta().unwrap_or(Kind::Value);
                self.data.lock().expect("listing").entries.push(row.clone());
                Ok(Reply::Saved(Box::new(row)))
            }
            Op::Update(old, body) => {
                assert!(matches!(
                    &body.secret,
                    Secret::Login {
                        fields: LoginInput::Saved {
                            password: None,
                            totp: TotpInput::Remove,
                            ..
                        },
                        ..
                    }
                ));
                self.record("remove-code");
                Ok(Reply::Saved(old.clone()))
            }
            Op::Delete(_) => {
                self.record("delete");
                self.data.lock().expect("listing").entries.clear();
                Ok(Reply::Deleted)
            }
        }
    }
}
fn open(data: VaultListing) -> (Session<Sidebar>, Arc<Fixture>) {
    let host = Arc::new(Fixture {
        data: Mutex::new(data),
        ..Default::default()
    });
    let mut app = Sidebar::fixture();
    app.dock.vault.host = Some(host.clone());
    let mut ui = Session::new(app, 710., 680.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    run(&mut ui);
    (ui, host)
}
pub(super) fn run(ui: &mut Session<Sidebar>) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(LOAD))
        .expect("vault work");
    assert!(ui.complete(request.run().expect("fixture response")));
}
pub(super) fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
pub(super) fn text(ui: &mut Session<Sidebar>, key: Key, value: &str) {
    assert!(ui.input(key, Input::Edit(value.into())), "{key}");
}
fn secret(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Secret(CANARY.into())));
    verify_masked(ui);
}
fn verify_masked(ui: &Session<Sidebar>) {
    for node in ui.nodes() {
        let leaked = match &node.control {
            Control::Field { name, value, .. } => name.contains(CANARY) || value.contains(CANARY),
            Control::Document { text, .. } => text.text().contains(CANARY),
            other => other.name().contains(CANARY),
        };
        assert!(!leaked, "A value was exposed");
    }
}
pub(super) fn choose(ui: &mut Session<Sidebar>, key: Key, index: usize) {
    let Control::List { rows, .. } = &ui.node(key).expect("list").control else {
        panic!("missing list")
    };
    let id = rows.items()[index].id;
    assert!(ui.input(key, Input::Open(id)));
}
fn menu(ui: &mut Session<Sidebar>, key: Key, index: usize) {
    press(ui, key);
    choose(ui, "vault-options", index);
}
fn listing() -> VaultListing {
    VaultListing {
        entries: vec![entry()],
        bruhs: vec![VaultBruh {
            agent_id: "test-bruh".into(),
            name: "Gardener".into(),
        }],
        ..Default::default()
    }
}

#[test]
fn settings_vault_masks_login_submission_and_rejects_a_changed_bruh() {
    let (mut ui, host) = open(VaultListing {
        entries: vec![],
        ..listing()
    });
    press(&mut ui, NEW);
    text(&mut ui, "vault-name", "Orchard");
    text(&mut ui, "vault-url", "https://garden.example.invalid/");
    secret(&mut ui, "vault-password");
    let clear = ui.node("vault-password").unwrap().control.secure_clear();
    menu(&mut ui, "vault-scope", 2);
    menu(&mut ui, "vault-bruh", 0);
    assert_ne!(
        ui.node("vault-password").unwrap().control.secure_clear(),
        clear
    );
    press(&mut ui, "vault-save");
    assert_eq!(
        ui.node("vault-error").unwrap().control.name(),
        model::ENTER_PASSWORD
    );
    secret(&mut ui, "vault-password");
    press(&mut ui, "vault-password");
    host.data.lock().unwrap().bruhs[0].name = "Someone else".into();
    run(&mut ui);
    run(&mut ui);
    assert_eq!(
        ui.node("vault-notice").unwrap().control.name(),
        model::ENTRY_CHANGED
    );
    assert!(host.events().is_empty());
    press(&mut ui, NEW);
    text(&mut ui, "vault-name", "Orchard");
    text(&mut ui, "vault-url", "https://garden.example.invalid/");
    menu(&mut ui, "vault-scope", 2);
    menu(&mut ui, "vault-bruh", 0);
    secret(&mut ui, "vault-password");
    press(&mut ui, "vault-save");
    run(&mut ui);
    run(&mut ui);
    assert_eq!(host.events(), ["login"]);
    verify_masked(&ui);
}

#[test]
fn settings_vault_hides_secrets_on_kind_change_search_and_navigation() {
    let (mut ui, host) = open(VaultListing::default());
    press(&mut ui, NEW);
    text(&mut ui, "vault-name", "Key");
    secret(&mut ui, "vault-password");
    menu(&mut ui, "vault-kind", 1);
    assert!(ui.node("vault-password").is_none());
    press(&mut ui, "vault-save");
    assert_eq!(
        ui.node("vault-error").unwrap().control.name(),
        model::ENTER_VALUE
    );
    secret(&mut ui, "vault-value");
    ui.dispatch(edit(Edit::Find));
    ui.dispatch(edit(Edit::Collapse));
    assert!(ui.node("vault-value").is_none());
    press(&mut ui, NEW);
    text(&mut ui, "vault-name", "Key");
    menu(&mut ui, "vault-kind", 1);
    press(&mut ui, "vault-save");
    assert_eq!(
        ui.node("vault-error").unwrap().control.name(),
        model::ENTER_VALUE
    );
    secret(&mut ui, "vault-value");
    press(&mut ui, "vault-save");
    assert!(ui.node("vault-value").is_none());
    press(&mut ui, "settings-close");
    run(&mut ui);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(host.events(), ["key"]);
    verify_masked(&ui);
}

#[test]
fn settings_vault_edit_locks_scope_origin_and_kind_and_supports_removing_a_code() {
    let (mut ui, host) = open(listing());
    text(&mut ui, QUERY, "missing");
    assert!(ui.node("vault-no-match").is_some());
    text(&mut ui, QUERY, "synthetic");
    press(&mut ui, QUERY);
    press(&mut ui, "vault-check");
    run(&mut ui);
    assert_eq!(
        ui.node("vault-notice").unwrap().control.name(),
        model::CHECK_OK
    );
    press(&mut ui, "vault-edit");
    for key in [
        "vault-kind",
        "vault-url",
        "vault-name",
        "vault-scope",
        "vault-project",
    ] {
        assert!(ui.node(key).is_none());
    }
    secret(&mut ui, "vault-totp");
    press(&mut ui, "vault-remove-code");
    assert!(ui.node("vault-totp").is_none());
    press(&mut ui, "vault-save");
    run(&mut ui);
    run(&mut ui);
    assert_eq!(host.events(), ["check", "remove-code"]);
    verify_masked(&ui);
}

#[test]
fn settings_vault_delete_requires_the_current_confirmation_and_matching_scope() {
    let (mut ui, host) = open(listing());
    choose(&mut ui, LIST, 0);
    press(&mut ui, "vault-delete");
    assert_eq!(ui.take_focus(), Some("vault-keep"));
    let id = ui
        .model()
        .dock
        .settings
        .vault
        .as_ref()
        .unwrap()
        .delete
        .unwrap();
    assert!(ui.dismiss_dialog());
    press(&mut ui, "vault-delete");
    ui.dispatch(act(Change::Delete(id)));
    assert!(ui.node("vault-confirm").is_some());
    host.data.lock().unwrap().entries[0].scope = Scope::Global;
    press(&mut ui, "vault-confirm");
    run(&mut ui);
    run(&mut ui);
    assert!(host.events().is_empty());
    assert_eq!(
        ui.node("vault-notice").unwrap().control.name(),
        model::ENTRY_CHANGED
    );
    choose(&mut ui, LIST, 0);
    press(&mut ui, "vault-delete");
    press(&mut ui, "vault-confirm");
    run(&mut ui);
    run(&mut ui);
    assert_eq!(host.events(), ["delete"]);
    assert!(ui.node("vault-empty").is_some());
}

#[test]
fn settings_vault_unauthorized_or_ambiguous_replies_never_repeat_a_mutation() {
    let (mut ui, host) = open(listing());
    choose(&mut ui, LIST, 0);
    press(&mut ui, "vault-delete");
    *host.error.lock().unwrap() = Some(VaultProblem::Uncertain);
    press(&mut ui, "vault-confirm");
    run(&mut ui);
    run(&mut ui);
    assert_eq!(
        ui.node("vault-notice").unwrap().control.name(),
        model::MAY_HAVE_CHANGED
    );
    *host.error.lock().unwrap() = Some(VaultProblem::OwnerOnly);
    press(&mut ui, REFRESH);
    run(&mut ui);
    assert!(ui.node(NEW).is_none());
    assert!(ui.node(LIST).is_none());
    assert_eq!(
        ui.node("vault-error").unwrap().control.name(),
        model::OPEN_FROM_OWN_ADDRESS
    );
    assert!(host.events().is_empty());
}

#[test]
fn settings_vault_validates_linked_items_and_disallows_editing_unknown_kinds() {
    for (index, reference, kind) in [
        (2, "op://Orchard/Calendar/key", "one_password"),
        (
            3,
            "bw://00000000-0000-4000-8000-000000000000/password",
            "bitwarden",
        ),
    ] {
        let (mut ui, host) = open(VaultListing::default());
        press(&mut ui, NEW);
        menu(&mut ui, "vault-kind", index);
        assert!(ui.node("vault-value").is_none());
        text(&mut ui, "vault-name", "Calendar");
        text(&mut ui, "vault-reference", "invalid");
        press(&mut ui, "vault-save");
        assert!(ui.node("vault-error").is_some());
        text(&mut ui, "vault-reference", reference);
        press(&mut ui, "vault-save");
        run(&mut ui);
        run(&mut ui);
        assert_eq!(host.events(), [kind]);
    }
    let mut data = listing();
    data.entries[0].kind = Kind::Other;
    let (mut ui, _) = open(data);
    choose(&mut ui, LIST, 0);
    for key in ["vault-edit", "vault-check"] {
        assert!(ui.node(key).is_none());
    }
    assert!(ui.node("vault-delete").is_some());
}

#[test]
fn settings_vault_secret_providers_require_an_explicit_visit_before_reading_configuration() {
    let (mut ui, host) = open(VaultListing::default());
    assert!(
        ui.node("vault-providers").is_some(),
        "Secret providers are missing from Vault"
    );
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.key() != Some(LOAD)));
    press(&mut ui, "vault-providers");
    run(&mut ui);
    assert!(ui.node("secret-providers-unavailable").is_some());
    assert!(ui.node("secret-provider-add").is_none());
    assert!(ui.dismiss_dialog());
    assert!(ui.node(NEW).is_some());
    assert!(host.events().is_empty());
}

#[test]
fn settings_vault_shows_its_controls_while_the_entries_load() {
    let mut app = Sidebar::fixture();
    app.dock.vault.host = Some(Arc::new(Fixture {
        data: Mutex::new(listing()),
        ..Default::default()
    }));
    let mut ui = Session::new(app, 710., 680.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    assert_eq!(
        ui.node("vault-wait").unwrap().control.name(),
        "Loading the vault."
    );
    assert!(ui.node(sources::LINK).is_some());
    for key in [REFRESH, NEW] {
        assert!(ui.node(key).is_some(), "{key} is missing");
        assert!(!ui.input(key, Input::Activate), "{key} acts too early");
    }
    run(&mut ui);
    assert!(ui.node("vault-wait").is_none());
    press(&mut ui, NEW);
    assert!(ui.node("vault-name").is_some());
}

#[test]
fn settings_vault_opens_secret_providers_while_the_entries_load() {
    let host = Arc::new(Fixture {
        data: Mutex::new(listing()),
        ..Default::default()
    });
    for left_early in [false, true] {
        let mut app = Sidebar::fixture();
        app.dock.vault.host = Some(host.clone());
        let mut ui = Session::new(app, 710., 680.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        press(&mut ui, LINK);
        press(&mut ui, sources::LINK);
        assert!(ui.node("secret-providers-title").is_some());
        assert_eq!(ui.take_focus(), Some("secret-providers-back"));
        if left_early {
            assert!(ui.dismiss_dialog());
            assert_eq!(ui.take_focus(), Some(sources::LINK));
            run(&mut ui);
        } else {
            let wait = "secret-providers-wait";
            assert!(ui.node(wait).is_some());
            run(&mut ui);
            assert!(ui.node(wait).is_some());
            run(&mut ui);
            assert!(ui.node(wait).is_none());
            assert!(ui.node("secret-providers-unavailable").is_some());
            assert!(ui.dismiss_dialog());
        }
        assert!(ui.node(QUERY).is_some(), "the entries finished loading");
        assert!(ui.input(NEW, Input::Activate));
    }
}

#[test]
fn settings_vault_lines_its_rows_up_with_the_card_padding() {
    let mut app = Sidebar::fixture();
    app.dock.vault.host = Some(Arc::new(Fixture {
        data: Mutex::new(listing()),
        ..Default::default()
    }));
    let mut ui = Session::new(app, 1100., 680.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    let left = |ui: &Session<Sidebar>, key| ui.node(key).unwrap().bounds.x;
    let edge = left(&ui, sources::LINK);
    assert_eq!(left(&ui, "vault-wait"), edge - 2., "labels carry 2 points");
    run(&mut ui);
    assert_eq!(left(&ui, QUERY), edge);
    assert_eq!(left(&ui, LIST), edge);
}

#[test]
fn settings_vault_notes_use_small_text_and_its_icons_match_the_other_pages() {
    let (mut ui, _) = open(listing());
    text(&mut ui, QUERY, "missing");
    let Control::Label {
        style: Some(note), ..
    } = &ui.node("vault-no-match").unwrap().control
    else {
        panic!("expected a styled note")
    };
    assert_eq!(
        note.text.size,
        crate::appearance::small_label().size,
        "Vault notes should use small text"
    );
    for key in [REFRESH, sources::LINK] {
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected a styled button")
        };
        assert_eq!(style.svg_size, Some(16), "{key}");
    }
}

#[test]
fn settings_vault_refresh_is_as_wide_as_the_desktop_button() {
    let (ui, _) = open(listing());
    let refresh = ui.node(REFRESH).unwrap().bounds;
    assert_eq!(refresh.width, 34., "the refresh button is too narrow");
}
