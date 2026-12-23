use super::*;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    connected: Mutex<bool>,
    finished: Mutex<bool>,
    calls: Mutex<Vec<String>>,
}

impl Fake {
    fn say(&self, call: impl Into<String>) {
        self.calls.lock().expect("fixture").push(call.into());
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("fixture").clone()
    }
}

impl AccountHost for Fake {
    fn list(&self) -> Result<Vec<ServiceConnection>, String> {
        let connected = *self.connected.lock().expect("fixture");
        Ok(PROVIDERS
            .into_iter()
            .map(|provider| {
                let github = provider == ServiceProvider::Github;
                ServiceConnection {
                    id: (github && connected).then(|| "one".into()),
                    provider,
                    configured: provider != ServiceProvider::Microsoft,
                    account: (github && connected).then(|| "orchard@example.test".into()),
                    scopes: Vec::new(),
                    state: if github && connected {
                        ConnectionState::Connected
                    } else {
                        ConnectionState::Disconnected
                    },
                    mailbox_id: None,
                }
            })
            .collect())
    }
    fn sign_in(&self, provider: ServiceProvider, account: Option<&str>) -> Result<String, String> {
        self.say(format!(
            "sign in {} {}",
            provider.id(),
            account.unwrap_or("new")
        ));
        Ok("attempt".into())
    }
    fn attempt(&self, id: &str) -> Result<ConnectionAttempt, String> {
        let finished = *self.finished.lock().expect("fixture");
        *self.connected.lock().expect("fixture") |= finished;
        Ok(ConnectionAttempt {
            id: id.into(),
            state: if finished {
                AttemptState::Connected
            } else {
                AttemptState::Pending
            },
            message: None,
        })
    }
    fn cancel(&self, id: &str) {
        self.say(format!("cancel {id}"));
    }
    fn disconnect(&self, provider: ServiceProvider, id: &str) -> Result<(), String> {
        self.say(format!("disconnect {} {id}", provider.id()));
        *self.connected.lock().expect("fixture") = false;
        Ok(())
    }
}

struct Waiting;

impl VaultHost for Waiting {
    fn vault(&self, _: &VaultRequest) -> Result<VaultReply, VaultProblem> {
        unreachable!("the vault never finishes loading")
    }
}

fn open(width: f64) -> (Session<Sidebar>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.vault.host = Some(Arc::new(Waiting));
    sidebar.dock.vault.accounts = Some(fake.clone());
    let mut ui = Session::new(sidebar, width, 820.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-vault");
    ui.take_requests();
    (ui, fake)
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn finish(ui: &mut Session<Sidebar>, key: Key) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(job.run().expect("a reply")));
}

fn words(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Label { text, .. } = &ui.node(key).unwrap_or_else(|| panic!("{key}")).control
    else {
        panic!("{key} is not a label")
    };
    text.to_string()
}

#[test]
fn connected_accounts_open_while_the_vault_is_still_loading() {
    for width in [1100., 650.] {
        let (mut ui, fake) = open(width);
        let link = ui.node(LINK).expect("Connected accounts is missing");
        assert_eq!(link.control.expanded(), Some(false));
        let above = ui.node(sources::LINK).expect("secret providers").bounds;
        assert!(link.bounds.y >= above.y + above.height);
        press(&mut ui, LINK);
        assert_eq!(ui.node(LINK).unwrap().control.expanded(), Some(true));
        assert_eq!(words(&ui, "service-github-status"), "Loading account…");
        finish(&mut ui, LOAD);
        assert_eq!(words(&ui, "service-github-status"), "Not connected");
        assert_eq!(
            words(&ui, "service-microsoft-status"),
            "Unavailable on this device"
        );
        assert!(ui.node("service-microsoft-connect").is_none());
        assert!(ui.node("service-github-disconnect").is_none());
        for key in ["service-github-connect", "vault-accounts-refresh"] {
            let frame = ui.node(key).unwrap().bounds;
            assert!(frame.x + frame.width <= width, "{key}");
        }
        assert!(fake.calls().is_empty(), "opening the list started a login");
        press(&mut ui, LINK);
        assert!(ui.node("service-github").is_none());
    }
}

#[test]
fn a_login_finishes_in_the_browser_and_can_be_disconnected() {
    let (mut ui, fake) = open(1100.);
    press(&mut ui, LINK);
    finish(&mut ui, LOAD);
    press(&mut ui, "service-github-connect");
    assert_eq!(
        words(&ui, "service-github-status"),
        "Waiting for browser login…"
    );
    finish(&mut ui, CHANGE);
    finish(&mut ui, POLL);
    finish(&mut ui, LOAD);
    *fake.finished.lock().expect("fixture") = true;
    finish(&mut ui, POLL);
    finish(&mut ui, LOAD);
    finish(&mut ui, LOAD);
    assert_eq!(
        words(&ui, "service-github-status"),
        "orchard@example.test\nConnected"
    );
    assert!(ui.node("vault-accounts-note").is_some());
    press(&mut ui, "service-github-disconnect");
    finish(&mut ui, CHANGE);
    assert_eq!(words(&ui, "service-github-status"), "Not connected");
    assert_eq!(
        fake.calls(),
        [
            "sign in github new",
            "cancel attempt",
            "disconnect github one"
        ]
    );
}

#[test]
fn cancelling_or_leaving_never_leaves_a_login_waiting() {
    let (mut ui, fake) = open(1100.);
    press(&mut ui, LINK);
    finish(&mut ui, LOAD);
    press(&mut ui, "service-google-connect");
    finish(&mut ui, CHANGE);
    press(&mut ui, "service-google-cancel");
    assert_eq!(words(&ui, "service-google-status"), "Not connected");
    press(&mut ui, "service-google-connect");
    finish(&mut ui, CHANGE);
    press(&mut ui, "settings-close");
    press(&mut ui, "settings");
    press(&mut ui, "settings-vault");
    press(&mut ui, LINK);
    let login = Arc::new(Login {
        host: fake.clone(),
        id: "late".into(),
    });
    ui.dispatch(act(Event::Started(1, Ok(login))));
    assert_eq!(
        fake.calls(),
        [
            "sign in google new",
            "cancel attempt",
            "sign in google new",
            "cancel attempt",
            "cancel late"
        ]
    );
}
