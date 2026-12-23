use super::*;
use bruhs_models::{
    apps::AppsBruh,
    crew::{set_listing_grant, APPS_PROTOCOL},
    secrets::SavedCredentialState,
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

const CANARY: &str = "synthetic-plugins-credential";

struct Fake {
    data: Mutex<AppsListing>,
    sent: Mutex<Vec<&'static str>>,
}
fn account(id: &str, app: &str) -> AppAccount {
    AppAccount {
        id: id.into(),
        app: app.into(),
        name: "Orchard".into(),
        account: "owner".into(),
        scope: CredentialScope::Global,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}
impl Host for Fake {
    fn list(&self) -> Result<AppsListing, Failure> {
        Ok(self.data.lock().expect("listing").clone())
    }
    fn apply(&self, op: &Operation) -> Result<Outcome, Failure> {
        let mut data = self.data.lock().expect("listing");
        let mut sent = self.sent.lock().expect("writes");
        match op {
            Operation::Connect(form) => {
                assert!(form.token == CANARY);
                assert_eq!(form.app, "linear");
                assert_eq!(
                    form.scope,
                    CredentialScope::Bruh {
                        agent_id: "hazel".into()
                    }
                );
                data.accounts.push(AppAccount {
                    name: if form.name.as_deref() == Some("Echo") {
                        CANARY.into()
                    } else {
                        "Orchard".into()
                    },
                    scope: form.scope.clone(),
                    ..account("new", "linear")
                });
                sent.push("connect");
            }
            Operation::Replace(id, form) => {
                assert_eq!(id, "one");
                assert!(form.token == CANARY);
                sent.push("replace");
            }
            Operation::Grant { agent, grant, on } => {
                assert_eq!(agent, "hazel");
                assert!(matches!(grant,AppGrant::Token{entry_id} if entry_id=="one"));
                set_listing_grant(&mut data, agent, grant, *on);
                sent.push(if *on { "grant" } else { "revoke" });
            }
            Operation::Disconnect(id) => {
                assert_eq!(id, "one");
                data.accounts.retain(|a| a.id != *id);
                for agent in &mut data.bruhs {
                    agent.apps.retain(|a| a != id);
                }
                sent.push("disconnect");
            }
            Operation::Test(id) => {
                assert_eq!(id, "one");
                sent.push("test");
                return Ok(Outcome::Tested(false));
            }
        }
        drop(sent);
        drop(data);
        Ok(Outcome::Changed)
    }
}
fn model(read_only: bool, protocol: u32) -> (Session<Sidebar>, Arc<Fake>) {
    let listing = AppsListing {
        protocol,
        accounts: vec![
            account("one", "github"),
            AppAccount {
                state: SavedCredentialState::NeedsAttention,
                ..account("stripe", "stripe")
            },
        ],
        bruhs: vec![AppsBruh {
            agent_id: "hazel".into(),
            name: "Hazel".into(),
            apps: vec![],
            mail: vec!["inbox".into()],
            unavailable: None,
            look: Default::default(),
        }],
        ..Default::default()
    };
    let host = Arc::new(Fake {
        data: Mutex::new(listing),
        sent: Mutex::default(),
    });
    let mut model = crate::chat::build(
        "Orchard".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.dock.plugins.host = Some(host.clone());
    let tracker = host.clone();
    model.dock.about = Some(About {
        version: "fixture",
        load: || unreachable!(),
        open: Arc::new(move |url| {
            assert_eq!(
                url,
                apps::connector("linear").expect("connector").token_help_url
            );
            tracker.sent.lock().expect("calls").push("help");
            true
        }),
    });
    if read_only {
        model.dock.library.source = Some("readonly".into());
    }
    let mut ui = Session::new(model, 1250., 820.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    if !read_only {
        run(&mut ui, LOAD);
    }
    (ui, host)
}
fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn run(ui: &mut Session<Sidebar>, key: Key) {
    let worker = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(worker.run().expect("worker response")));
    hidden(ui);
}
fn hidden(ui: &Session<Sidebar>) {
    for node in ui.nodes() {
        assert!(!node.control.name().contains(CANARY));
        if let Control::Field { value, .. } = &node.control {
            assert!(!value.contains(CANARY));
        }
    }
}
fn items(ui: &Session<Sidebar>, key: Key) -> Vec<Item> {
    let Control::List { rows, .. } = &ui.node(key).expect("list").control else {
        panic!("expected list")
    };
    rows.items().to_vec()
}
fn choose(ui: &mut Session<Sidebar>, key: Key, name: &str) {
    let id = items(ui, key)
        .iter()
        .find(|i| i.label.as_ref() == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .id;
    assert!(ui.input(key, Input::Open(id)));
}
fn token(ui: &mut Session<Sidebar>) {
    assert!(ui.node(TOKEN).expect("token").control.is_secure());
    assert!(!ui.node(TOKEN).expect("token").control.secure_shown());
    assert!(ui.input(TOKEN, Input::Secret(CANARY.into())));
    hidden(ui);
}

#[test]
fn grouped_filters_and_failed_tests_preserve_identity_and_moves_between_inbox_and_plugins() {
    let (mut ui, host) = model(false, APPS_PROTOCOL);
    let rows = items(&ui, LIST);
    assert_eq!(
        rows.iter()
            .filter(|i| i.heading)
            .map(|i| i.label.as_ref())
            .collect::<Vec<_>>(),
        apps::PLUGIN_GROUPS
    );
    assert!(ui.input(FILTER, Input::Edit("unmatched".into())));
    assert!(ui.node("plugins-empty").is_some());
    assert!(ui.input(FILTER, Input::Edit("GitH".into())));
    assert_eq!(items(&ui, LIST).len(), 2);
    choose(&mut ui, LIST, "GitHub");
    press(&mut ui, "plugin-test");
    run(&mut ui, SAVE);
    assert!(ui.node("plugin-attention").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(items(&ui, LIST)[0].label.as_ref(), apps::ATTENTION_GROUP);
    assert!(ui.input(LINK, Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-vault"));
    assert!(ui.input("settings-vault", Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-environments"));
    assert!(ui.input("settings-environments", Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-inbox"));
    press(&mut ui, "settings-inbox");
    assert!(ui.node(FILTER).is_none());
    host.data.lock().expect("listing").accounts.clear();
    press(&mut ui, LINK);
    run(&mut ui, LOAD);
    assert_eq!(items(&ui, LIST)[0].label.as_ref(), apps::INACTIVE_GROUP);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn shared_grants_and_disconnect_require_current_review_and_preserve_mail_access() {
    let (mut ui, host) = model(false, APPS_PROTOCOL);
    choose(&mut ui, LIST, "GitHub");
    for expected in [true, false, true] {
        choose(&mut ui, GRANTS, "Hazel");
        assert!(ui.node("plugin-review").is_some());
        assert_eq!(ui.take_focus(), Some(BACK));
        press(&mut ui, "plugin-confirm");
        assert!(!ui.input("plugin-confirm", Input::Activate));
        run(&mut ui, SAVE);
        assert_eq!(items(&ui, GRANTS)[0].checked, Some(expected));
    }
    press(&mut ui, "plugin-disconnect");
    let page = ui.model().dock.settings.plugins.as_ref().expect("page");
    let old = page.review.as_ref().expect("review").0;
    assert!(ui.dismiss_dialog());
    press(&mut ui, "plugin-disconnect");
    ui.dispatch(act(Change::Confirm(old)));
    assert!(ui.node("plugin-confirm").is_some());
    press(&mut ui, "plugin-confirm");
    run(&mut ui, SAVE);
    assert_eq!(
        *host.sent.lock().expect("sent"),
        ["grant", "revoke", "grant", "disconnect"]
    );
    let data = host.data.lock().expect("data");
    assert!(data.bruhs[0].apps.is_empty());
    assert_eq!(data.bruhs[0].mail, ["inbox"]);
}

#[test]
fn connect_and_replace_use_masked_write_only_tokens_and_clear_hidden_forms() {
    let (mut ui, host) = model(false, APPS_PROTOCOL);
    choose(&mut ui, LIST, "Linear");
    token(&mut ui);
    assert!(ui.input("settings-search", Input::Edit("plugins".into())));
    assert!(ui.node(TOKEN).is_none());
    assert!(ui.input("settings-search", Input::Activate));
    run(&mut ui, LOAD);
    choose(&mut ui, LIST, "Linear");
    assert!(!ui.input("plugin-submit", Input::Activate));
    press(&mut ui, "plugin-scope");
    choose(&mut ui, "plugin-owner", "Hazel");
    assert!(ui.input(TOKEN, Input::Secret("bad".into())));
    press(&mut ui, "plugin-submit");
    assert!(ui.node("plugins-notice").is_some());
    token(&mut ui);
    press(&mut ui, "plugin-submit");
    assert!(ui.node(TOKEN).is_none());
    run(&mut ui, SAVE);
    choose(&mut ui, LIST, "Linear");
    assert!(ui.node(GRANTS).is_none());
    press(&mut ui, BACK);
    choose(&mut ui, LIST, "GitHub");
    press(&mut ui, "plugin-replace");
    token(&mut ui);
    press(&mut ui, "plugin-submit");
    run(&mut ui, SAVE);
    assert_eq!(*host.sent.lock().expect("sent"), ["connect", "replace"]);
    press(&mut ui, "plugin-replace");
    assert!(!ui.input("plugin-submit", Input::Activate));
}

#[test]
fn stale_confirmation_or_navigation_before_dispatch_never_sends() {
    for navigate in [true, false] {
        let (mut ui, host) = model(false, APPS_PROTOCOL);
        choose(&mut ui, LIST, "GitHub");
        press(&mut ui, "plugin-disconnect");
        press(&mut ui, "plugin-confirm");
        let job = ui
            .take_requests()
            .into_iter()
            .find(|r| r.key() == Some(SAVE))
            .expect("pending write");
        if navigate {
            press(&mut ui, "settings-appearance");
        } else {
            host.data.lock().expect("data").accounts[0].account = "different".into();
        }
        assert!(ui.complete(job.run().expect("completion")));
        assert!(host.sent.lock().expect("sent").is_empty());
        if navigate {
            assert!(ui.node("width-wide").is_some())
        } else {
            assert!(ui.node("plugins-notice").is_some());
            assert!(ui.node(LIST).is_none());
        }
    }
}
#[test]
fn malformed_duplicate_accounts_read_only_profiles_and_old_grant_protocols_stay_safe() {
    let (mut ui, host) = model(false, 0);
    choose(&mut ui, LIST, "GitHub");
    assert!(ui.node(GRANTS).is_none());
    assert!(ui.node("plugin-grants-blocked").is_some());
    press(&mut ui, BACK);
    host.data
        .lock()
        .expect("data")
        .accounts
        .push(account("one", "linear"));
    press(&mut ui, REFRESH);
    run(&mut ui, LOAD);
    assert!(ui.node(LIST).is_none());
    assert!(ui.node("plugins-notice").is_some());
    let (mut ui, _) = model(true, APPS_PROTOCOL);
    assert!(ui.node("plugins-unavailable").is_some());
    assert!(ui.take_requests().iter().all(|r| r.key() != Some(LOAD)));
}

#[test]
fn a_successfully_replaced_token_clears_an_earlier_failed_test() {
    let (mut ui, _) = model(false, APPS_PROTOCOL);
    choose(&mut ui, LIST, "GitHub");
    press(&mut ui, "plugin-test");
    run(&mut ui, SAVE);
    assert!(ui.node("plugin-attention").is_some());
    press(&mut ui, "plugin-replace");
    token(&mut ui);
    press(&mut ui, "plugin-submit");
    run(&mut ui, SAVE);
    assert!(
        ui.node("plugin-attention").is_none(),
        "replaced token still reports a failed test"
    );
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn connect_discards_metadata_that_echoes_the_submitted_token() {
    let (mut ui, _) = model(false, APPS_PROTOCOL);
    choose(&mut ui, LIST, "Linear");
    assert!(ui.input("plugin-name", Input::Edit("Echo".into())));
    press(&mut ui, "plugin-scope");
    token(&mut ui);
    press(&mut ui, "plugin-submit");
    run(&mut ui, SAVE);
    assert!(ui.node(LIST).is_none());
    assert!(ui.node(TOKEN).is_none());
    assert!(ui.node("plugins-notice").is_some());
}

#[test]
fn token_help_only_uses_the_selected_catalog_link_while_the_form_is_visible() {
    let (mut ui, host) = model(false, APPS_PROTOCOL);
    choose(&mut ui, LIST, "Linear");
    token(&mut ui);
    press(&mut ui, "plugin-help");
    run(&mut ui, "plugins-help");
    assert_eq!(*host.sent.lock().expect("calls"), ["help"]);
    press(&mut ui, "plugin-help");
    assert!(ui.dismiss_dialog());
    run(&mut ui, "plugins-help");
    assert_eq!(*host.sent.lock().expect("calls"), ["help"]);
    assert!(ui.node(TOKEN).is_none());
}
