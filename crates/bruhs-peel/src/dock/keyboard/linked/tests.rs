use super::*;
use crate::chat::devices::{
    links::{Address, LinkRequest, Linked},
    Remote,
};
use crate::dock::settings::environments::tests::Fake;
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::*,
};
use peel::{Input, Session};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Weak};

pub(crate) const SECRET: &str = "synthetic shortcut token";
const COMMAND: &str = "thread.pin";

type Answer = Result<EnvironmentKeybindings, String>;

#[derive(Default)]
pub(crate) struct Shared {
    computers: Mutex<BTreeMap<Uuid, (Source, Answer)>>,
    calls: Mutex<Vec<String>>,
    offline: Mutex<Option<Uuid>>,
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn record(n: u128) -> Value {
    json!({"credential": id(n), "name": format!("Orchard {n}")})
}

impl Shared {
    fn add(&self, n: u128, editable: bool, rules: Vec<Keybinding>) {
        let source = Source {
            id: id(n),
            title: format!("Orchard {n}"),
            address: format!("https://orchard-{n}.invalid"),
        };
        let answer = Ok(EnvironmentKeybindings { editable, rules });
        let mut all = self.computers.lock().expect("unpoisoned");
        all.insert(id(n), (source, answer));
    }
    fn answer(&self, n: u128, answer: Answer) {
        self.computers
            .lock()
            .expect("unpoisoned")
            .get_mut(&id(n))
            .expect("a linked computer")
            .1 = answer;
    }
    fn rules(&self, n: u128) -> Vec<Keybinding> {
        let all = self.computers.lock().expect("unpoisoned");
        all[&id(n)].1.as_ref().expect("saved rules").rules.clone()
    }
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().expect("unpoisoned"))
    }
    fn log(&self, call: String) {
        self.calls.lock().expect("unpoisoned").push(call);
    }
}

impl Host for Shared {
    fn shortcut_sources(&self) -> Arc<[Source]> {
        let all = self.computers.lock().expect("unpoisoned");
        all.values().map(|(source, _)| source.clone()).collect()
    }
    fn link_shortcuts(&self, request: LinkRequest, pending: Weak<()>) -> Result<Linked, String> {
        assert_eq!(request.token.expose(), SECRET);
        self.log(match request.address {
            Address::Https(address) => format!("link {address}"),
            Address::Tunnel(_) => "link tunnel".into(),
        });
        pending.upgrade().ok_or("Linking was cancelled.")?;
        self.add(1, true, default_keybindings());
        Ok(Linked {
            record: record(1),
            replaced: None,
        })
    }
    fn unlink_shortcuts(&self, id: Uuid) -> Result<(), String> {
        self.log(format!("unlink {}", id.as_u128()));
        self.computers.lock().expect("unpoisoned").remove(&id);
        Ok(())
    }
    fn read_shortcuts(&self, manual: bool) -> Vec<EnvironmentReply> {
        self.log(if manual { "read again" } else { "read" }.into());
        let all = self.computers.lock().expect("unpoisoned");
        all.iter().map(|(id, c)| (*id, c.1.clone())).collect()
    }
    fn send_shortcut(&self, mut pending: PendingEdit) -> Delivery {
        let mut all = self.computers.lock().expect("unpoisoned");
        let mut replies = Vec::new();
        let mut error = None;
        for id in pending.targets.clone() {
            let Some((_, Ok(saved))) = all.get_mut(&id) else {
                continue;
            };
            if *self.offline.lock().expect("unpoisoned") == Some(id) {
                error = Some("Could not reach Orchard.".to_owned());
                replies.push((id, Err("Could not reach Orchard.".into())));
                continue;
            }
            if pending.acknowledged.insert(id) {
                self.log(format!("send {}", id.as_u128()));
                pending.edit.apply(&mut saved.rules).expect("a valid edit");
            }
            replies.push((id, Ok(saved.clone())));
        }
        drop(all);
        Delivery {
            pending,
            replies,
            error,
        }
    }
    fn open_shortcut_file(&self, id: Uuid) -> Result<(), String> {
        self.log(format!("open {}", id.as_u128()));
        Err("The editor is closed there.".into())
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        unreachable!()
    }
    fn set_grant(&self, _: GrantRequest, _: Option<&str>) -> Result<(), String> {
        unreachable!()
    }
    fn inventory(&self, _: &str) -> Result<DeviceInventory, String> {
        unreachable!()
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        unreachable!()
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        unreachable!()
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}

fn settle(ui: &mut Session<Sidebar>) {
    loop {
        let ready: Vec<_> = ui
            .take_requests()
            .into_iter()
            .filter(|job| job.delay().is_none())
            .collect();
        if ready.is_empty() {
            return;
        }
        for job in ready {
            assert!(ui.complete(job.run().expect("a result")));
        }
    }
}

fn open(host: &Arc<Shared>, width: f64, selected: Option<u128>) -> Session<Sidebar> {
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.environments.host = Some(Arc::new(Fake::default()));
    sidebar.dock.devices = Some(host.clone());
    let hosts: Vec<_> = host
        .shortcut_sources()
        .iter()
        .map(|source| record(source.id.as_u128()))
        .collect();
    let links = json!({"hosts": hosts, "selected": selected.map(id), "future": 1});
    sidebar.dock.environments.saved.shortcuts = links.as_object().cloned();
    let mut ui = Session::new(sidebar, width, 720.);
    ui.take_requests();
    assert!(ui.input("settings", Input::Activate));
    ui
}

fn keyboard(host: &Arc<Shared>, width: f64, selected: Option<u128>) -> Session<Sidebar> {
    let mut ui = open(host, width, selected);
    assert!(ui.input(LINK, Input::Activate));
    settle(&mut ui);
    ui.take_focus();
    ui
}

fn environments(ui: &mut Session<Sidebar>) {
    assert!(ui.input("settings-environments", Input::Activate));
    settle(ui);
    ui.take_focus();
}

fn press(ui: &mut Session<Sidebar>, key: &str) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn named(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).expect(key).control.name().to_owned()
}

fn status(ui: &Session<Sidebar>) -> String {
    named(ui, "keyboard-linked-detail")
}

fn poll(ui: &mut Session<Sidebar>) {
    ui.dispatch(act(Change::Poll));
    settle(ui);
}

fn find(ui: &mut Session<Sidebar>) {
    ui.input(FILTER, Input::Edit(command_label(COMMAND)));
    press(ui, FILTER);
}

fn key(rules: &[Keybinding]) -> &str {
    &rules
        .iter()
        .find(|r| r.command == COMMAND)
        .expect("a rule")
        .key
}

fn local(ui: &Session<Sidebar>) -> &str {
    key(ui.model().keybindings.rules())
}

fn retype(ui: &mut Session<Sidebar>, to: &str) {
    find(ui);
    assert_eq!(ui.take_focus(), Some(RECORD));
    assert!(ui.input("keyboard-key", Input::Edit(to.into())));
    press(ui, "keyboard-save");
}

#[test]
fn linked_shortcuts_stay_off_until_a_computer_is_linked() {
    let host = Arc::new(Shared::default());
    let mut ui = keyboard(&host, 1100., None);
    assert!(ui.node("keyboard-linked").is_none());
    retype(&mut ui, "mod+alt+p");
    assert_eq!(local(&ui), "mod+alt+p", "an edit here needs nobody else");
    settle(&mut ui);
    environments(&mut ui);
    assert!(host.calls().is_empty(), "{:?}", host.calls());
    for key in [
        "environment-shortcuts-local",
        "environment-shortcuts-name-1",
    ] {
        assert!(ui.node(key).is_none(), "{key}");
    }
}

#[test]
fn linked_shortcuts_are_saved_here_only_after_every_computer_confirms() {
    for width in [1100., 650.] {
        let host = Arc::new(Shared::default());
        host.add(1, true, default_keybindings());
        host.add(2, true, default_keybindings());
        let mut ui = keyboard(&host, width, None);
        assert_eq!(host.calls(), ["read again"]);
        assert_eq!(
            status(&ui),
            "Viewing this machine. Edits apply to all 3 environments."
        );
        assert!(ui.node("keyboard-restore").is_none());
        let before = local(&ui).to_owned();
        *host.offline.lock().unwrap() = Some(id(2));
        retype(&mut ui, "mod+alt+p");
        assert_eq!(status(&ui), "Checking linked environments…");
        assert_eq!(local(&ui), before, "nobody has confirmed the edit");
        settle(&mut ui);
        assert_eq!(status(&ui), "Could not reach Orchard.");
        assert_eq!(local(&ui), before);
        assert_eq!(key(&host.rules(1)), "mod+alt+p");
        assert!(!ui.input("keyboard-new", Input::Activate), "edits wait");
        poll(&mut ui);
        assert_eq!(host.calls(), ["send 1"], "a waiting edit pauses reading");

        *host.offline.lock().unwrap() = None;
        press(&mut ui, "keyboard-linked-retry");
        settle(&mut ui);
        assert_eq!(host.calls(), ["send 2"], "computer 1 already confirmed");
        assert_eq!(local(&ui), "mod+alt+p");
        assert_eq!(key(&host.rules(2)), "mod+alt+p");
        assert!(ui.node("keyboard-linked-retry").is_none());
        assert!(ui.input("keyboard-new", Input::Activate));
    }
}

#[test]
fn linked_shortcuts_can_leave_a_failed_edit() {
    let host = Arc::new(Shared::default());
    host.add(1, true, default_keybindings());
    let mut ui = keyboard(&host, 1100., None);
    let before = local(&ui).to_owned();
    *host.offline.lock().unwrap() = Some(id(1));
    retype(&mut ui, "mod+alt+p");
    settle(&mut ui);
    press(&mut ui, "keyboard-linked-dismiss");
    assert_eq!(local(&ui), before);
    assert!(status(&ui).starts_with("Viewing this machine."));
    assert!(ui.input("keyboard-new", Input::Activate));
}

#[test]
fn linked_shortcuts_that_allow_viewing_hold_every_edit_back() {
    let host = Arc::new(Shared::default());
    host.add(1, true, default_keybindings());
    host.add(2, false, default_keybindings());
    let mut ui = keyboard(&host, 1100., None);
    assert_eq!(status(&ui), "Read-only access on Orchard 2.");
    host.calls();
    assert!(!ui.input("keyboard-new", Input::Activate));
    ui.take_announcements();
    find(&mut ui);
    assert_eq!(ui.take_announcements(), ["Read-only access on Orchard 2."]);
    assert!(ui.node("keyboard-key").is_none());
    let page = ui.model().dock.keyboard.as_ref().unwrap();
    let (rules, row) = (page.rules.clone(), page.rows().items()[0].id);
    for command in [MENU_ADD, menu_key(MENU_REMOVE, 1), menu_key(CAPTURE, 1)] {
        ui.dispatch(change(Edit::Menu(row, command, rules.clone())));
    }
    settle(&mut ui);
    assert!(host.calls().is_empty());
    assert!(ui.model().keybindings.saved().is_none());

    host.answer(2, Err("Could not reach Orchard 2.".into()));
    poll(&mut ui);
    assert_eq!(
        status(&ui),
        "Could not reach Orchard 2. Edits apply to 2 connected environments."
    );
    host.calls();
    retype(&mut ui, "mod+alt+p");
    settle(&mut ui);
    assert_eq!(host.calls(), ["send 1"]);
    assert_eq!(local(&ui), "mod+alt+p");
}

#[test]
fn linked_shortcuts_show_the_chosen_computer_without_running_its_keys() {
    let host = Arc::new(Shared::default());
    let mut theirs = default_keybindings();
    theirs.retain(|rule| rule.command == COMMAND);
    theirs[0].key = "mod+alt+9".into();
    host.add(1, true, theirs);
    let mut ui = open(&host, 650., None);
    environments(&mut ui);
    assert_eq!(
        named(&ui, "environment-shortcuts-access-1"),
        "Can edit shortcuts"
    );
    press(&mut ui, "environment-shortcuts-view-1");
    settle(&mut ui);
    let rows = |ui: &Session<Sidebar>| {
        let page = ui.model().dock.keyboard.as_ref().unwrap();
        page.rows().items().len()
    };
    assert_eq!(rows(&ui), 1);
    assert!(status(&ui).starts_with("Viewing Orchard 1."));
    assert!(ui.model().keybindings.saved().is_none(), "ours still run");
    let saved = ui.model().dock.environments.saved.shortcuts.clone();
    assert_eq!(saved.unwrap()["selected"], json!(id(1)));

    host.calls();
    press(&mut ui, FILE);
    settle(&mut ui);
    assert_eq!(host.calls(), ["open 1"]);
    assert_eq!(status(&ui), "The editor is closed there.");
    press(&mut ui, "keyboard-linked-refresh");
    settle(&mut ui);
    assert!(status(&ui).starts_with("Viewing Orchard 1."));

    press(&mut ui, "keyboard-linked-environments");
    settle(&mut ui);
    press(&mut ui, "environment-shortcuts-view-local");
    settle(&mut ui);
    assert!(rows(&ui) > 1);
    let saved = ui.model().dock.environments.saved.shortcuts.clone();
    assert_eq!(saved.unwrap()["selected"], Value::Null);
}

#[test]
fn linked_shortcuts_keep_a_draft_but_not_its_access_when_editing_ends() {
    let host = Arc::new(Shared::default());
    host.add(1, true, default_keybindings());
    let mut ui = keyboard(&host, 1100., Some(1));
    find(&mut ui);
    assert!(ui.input("keyboard-key", Input::Edit("mod+alt+p".into())));
    let shared = |editable| {
        Ok(EnvironmentKeybindings {
            editable,
            rules: default_keybindings(),
        })
    };
    host.answer(1, shared(false));
    poll(&mut ui);
    assert!(named(&ui, "keyboard-stale").contains("your access"));
    assert!(!ui.input("keyboard-save", Input::Activate));
    ui.dispatch(change(Edit::Save));
    host.calls();
    settle(&mut ui);
    assert!(host.calls().is_empty());

    host.answer(1, shared(true));
    poll(&mut ui);
    assert!(ui.node("keyboard-stale").is_none(), "access came back");
    press(&mut ui, "keyboard-save");
    settle(&mut ui);
    assert_eq!(key(&host.rules(1)), "mod+alt+p");
    assert_eq!(local(&ui), "mod+alt+p");
}

#[test]
fn linked_shortcuts_are_read_only_while_their_pages_are_open() {
    let host = Arc::new(Shared::default());
    host.add(1, true, default_keybindings());
    let mut ui = keyboard(&host, 1100., None);
    host.calls();
    ui.dispatch(act(Change::Poll));
    let jobs = ui.take_requests();
    let waits = jobs.iter().find(|job| job.key() == Some(POLL)).unwrap();
    assert_eq!(waits.delay(), Some(INTERVAL));
    for job in jobs.into_iter().filter(|job| job.delay().is_none()) {
        ui.complete(job.run().unwrap());
    }
    assert_eq!(host.calls(), ["read"]);
    assert!(ui.dismiss_dialog());
    poll(&mut ui);
    assert!(host.calls().is_empty(), "nothing is open to refresh");
}

#[test]
fn linked_shortcuts_link_and_unlink_without_keeping_the_token() {
    for width in [1100., 650.] {
        let host = Arc::new(Shared::default());
        let mut ui = open(&host, width, None);
        environments(&mut ui);
        press(&mut ui, "environment-shortcuts-link");
        assert_eq!(
            named(&ui, "environment-link-token"),
            "Shortcut access token"
        );
        let address = " https://orchard-1.invalid ";
        assert!(ui.input("environment-link-address", Input::Edit(address.into())));
        assert!(ui.input("environment-link-token", Input::Secret(SECRET.into())));
        assert!(host.calls().is_empty(), "nothing is sent before Connect");
        press(&mut ui, "environment-link-connect");
        settle(&mut ui);
        assert_eq!(
            host.calls(),
            ["link https://orchard-1.invalid", "read again"]
        );
        assert_eq!(ui.take_focus(), Some("environment-shortcuts-link"));
        let saved = |ui: &Session<Sidebar>| {
            let saved = &ui.model().dock.environments.saved;
            assert_eq!(saved.projects, Some(serde_json::Map::new()));
            json!(saved.shortcuts)
        };
        let expected = json!({"hosts": [record(1)], "selected": id(1), "future": 1});
        assert_eq!(saved(&ui), expected, "and no token");

        press(&mut ui, "environment-shortcuts-leave-1");
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("environment-shortcuts-leave-1"));
        assert!(host.calls().is_empty());
        press(&mut ui, "environment-shortcuts-leave-1");
        press(&mut ui, "environment-unlink-confirm");
        settle(&mut ui);
        assert_eq!(host.calls(), ["unlink 1"]);
        let expected = json!({"hosts": [], "selected": null, "future": 1});
        assert_eq!(saved(&ui), expected);
        assert!(ui.node("environment-shortcuts-name-1").is_none());
    }
}

#[test]
fn linked_shortcuts_leave_unreadable_records_alone() {
    let host = Arc::new(Shared::default());
    host.add(1, true, default_keybindings());
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.environments.host = Some(Arc::new(Fake::default()));
    sidebar.dock.devices = Some(host.clone());
    sidebar.dock.environments.saved.shortcuts = None;
    let mut ui = Session::new(sidebar, 1100., 720.);
    ui.take_requests();
    assert!(ui.input("settings", Input::Activate));
    environments(&mut ui);
    assert!(ui.node("environment-shortcuts-link").is_none());
    assert!(ui.input(LINK, Input::Activate));
    settle(&mut ui);
    retype(&mut ui, "mod+alt+p");
    settle(&mut ui);
    assert!(host.calls().is_empty());
    assert_eq!(local(&ui), "mod+alt+p");
}
