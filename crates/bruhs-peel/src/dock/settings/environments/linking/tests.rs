use super::*;
use crate::chat::devices::Host as _;
use crate::dock::settings::environments::tests::{finish, press, Fake};
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::*,
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

const FAVORITES: Key = "environment-share-favorites";
const CONFIRM: Key = "environment-unlink-confirm";
pub(crate) const SECRET: &str = "synthetic token for test";

/// Links in memory. Nothing here reaches a network or a keychain.
#[derive(Default)]
pub(crate) struct Computers {
    pub(crate) sources: Mutex<Vec<Source>>,
    calls: Mutex<Vec<String>>,
    refuse: Mutex<Option<&'static str>>,
    replaced: Mutex<Option<Uuid>>,
}

impl Computers {
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().expect("calls"))
    }
    fn refused(&self) -> Result<(), String> {
        let refusal = self.refuse.lock().expect("refusal").take();
        refusal.map_or(Ok(()), |error| Err(error.into()))
    }
}

fn source(id: u128) -> Source {
    Source {
        id: Uuid::from_u128(id),
        title: format!("Orchard {id}"),
        address: format!("https://orchard-{id}.invalid"),
    }
}

fn record(id: u128) -> Value {
    json!({"credential": Uuid::from_u128(id), "name": format!("Orchard {id}")})
}

impl crate::chat::devices::Host for Computers {
    fn linked_sources(&self) -> Arc<[Source]> {
        self.sources.lock().expect("sources").clone().into()
    }
    fn link_projects(&self, request: LinkRequest, pending: Weak<()>) -> Result<Linked, String> {
        assert_eq!(request.token.expose(), SECRET);
        let place = match request.address {
            Address::Https(address) => address,
            Address::Tunnel(profile) => format!("tunnel {profile}"),
        };
        self.calls
            .lock()
            .expect("calls")
            .push(format!("link {place}"));
        self.refused()?;
        pending.upgrade().ok_or("Linking was cancelled.")?;
        let replaced = self.replaced.lock().expect("replaced").take();
        {
            let mut sources = self.sources.lock().expect("sources");
            sources.retain(|s| Some(s.id) != replaced && s.id != Uuid::from_u128(1));
            sources.push(source(1));
        }
        Ok(Linked {
            record: record(1),
            replaced,
        })
    }
    fn unlink_projects(&self, id: Uuid) -> Result<(), String> {
        self.calls
            .lock()
            .expect("calls")
            .push(format!("unlink {}", id.as_u128()));
        self.refused()?;
        self.sources.lock().expect("sources").retain(|s| s.id != id);
        Ok(())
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
    fn remote(
        &self,
        _: crate::chat::devices::Remote,
    ) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}

fn open(width: f64, saved: Saved, linked: &[u128]) -> (Session<Sidebar>, Arc<Computers>) {
    let host = Arc::new(Computers::default());
    *host.sources.lock().expect("sources") = linked.iter().copied().map(source).collect();
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.environments.host = Some(Arc::new(Fake::default()));
    sidebar.dock.environments.saved = saved;
    sidebar.dock.devices = Some(host.clone());
    let mut ui = Session::new(sidebar, width, 720.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui.dispatch(edit(Edit::Section(ENVIRONMENTS)));
    finish(&mut ui);
    ui.take_focus();
    (ui, host)
}

fn saved(ids: &[u128]) -> Saved {
    let hosts: Vec<_> = ids.iter().copied().map(record).collect();
    let runs: Vec<_> = ids
        .iter()
        .map(|id| json!({"host": Uuid::from_u128(*id), "run": id}))
        .collect();
    let links = json!({"hosts": hosts, "pending_runs": runs, "future": true});
    Saved {
        favorites: Some(false),
        links: links.as_object().cloned(),
    }
}

fn links(ui: &Session<Sidebar>) -> Value {
    json!(ui.model().dock.environments.saved.links)
}

fn run(ui: &mut Session<Sidebar>) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(WORK))
        .expect("the link request");
    assert!(ui.complete(job.run().expect("link result")));
}

fn type_token(ui: &mut Session<Sidebar>) {
    assert!(ui.input(TOKEN, Input::Secret(SECRET.into())));
}

fn hidden(ui: &Session<Sidebar>) {
    for node in ui.nodes() {
        assert!(!node.control.name().contains(SECRET), "The token is shown");
        if let Control::Field { value, .. } = &node.control {
            assert!(!value.contains(SECRET), "The token is shown");
        }
    }
    assert!(
        !links(ui).to_string().contains(SECRET),
        "The token is saved"
    );
}

fn named(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).expect(key).control.name().to_owned()
}

#[test]
fn settings_sharing_keeps_favorites_private_until_chosen() {
    for width in [1100., 650.] {
        let (mut ui, host) = open(width, Saved::default(), &[]);
        let on = |ui: &Session<Sidebar>| ui.model().dock.environments.saved.favorites;
        assert_eq!(on(&ui), Some(false));
        press(&mut ui, FAVORITES);
        assert_eq!(on(&ui), Some(true));
        press(&mut ui, FAVORITES);
        assert_eq!(on(&ui), Some(false));
        assert!(host.calls().is_empty(), "a preference sends nothing");
    }
}

#[test]
fn settings_sharing_links_a_computer_and_never_keeps_its_token() {
    for width in [1100., 650.] {
        let (mut ui, host) = open(width, Saved::default(), &[]);
        assert!(ui.node(LEAVE).is_none());
        press(&mut ui, OPEN);
        assert_eq!(ui.take_focus(), Some(ADDRESS));
        assert!(!ui.input(CONNECT, Input::Activate), "a token is needed");
        assert!(ui.input(ADDRESS, Input::Edit(" https://orchard-1.invalid ".into())));
        press(&mut ui, ADDRESS);
        assert_eq!(ui.take_focus(), Some(TOKEN));
        type_token(&mut ui);
        hidden(&ui);
        *host.refuse.lock().expect("refusal") = Some("That token was not accepted.");
        press(&mut ui, CONNECT);
        assert!(!ui.input(CONNECT, Input::Activate), "one request at a time");
        run(&mut ui);
        assert_eq!(
            named(&ui, "environment-link-error"),
            "That token was not accepted."
        );
        assert_eq!(ui.take_focus(), Some(TOKEN));
        assert_eq!(links(&ui), json!({}), "a refused link is not saved");
        press(&mut ui, CONNECT);
        run(&mut ui);
        assert_eq!(host.calls(), ["link https://orchard-1.invalid"; 2]);
        assert_eq!(ui.take_focus(), Some(OPEN));
        assert_eq!(links(&ui), json!({"hosts": [record(1)]}));
        assert_eq!(named(&ui, "environment-linked-detail"), "1 computer");
        hidden(&ui);
    }
}

#[test]
fn settings_sharing_drops_the_token_when_linking_is_left_early() {
    let (mut ui, host) = open(1100., Saved::default(), &[]);
    press(&mut ui, OPEN);
    let clear = ui.node(TOKEN).unwrap().control.secure_clear();
    type_token(&mut ui);
    press(&mut ui, CONNECT);
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(WORK))
        .expect("the link request");
    // The other computer answers first, then the person leaves.
    let answer = job.run().expect("link result");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(OPEN));
    assert!(ui.complete(answer));
    assert_eq!(links(&ui)["hosts"], json!([]));
    run(&mut ui);
    assert_eq!(host.calls(), ["link ", "unlink 1"]);
    assert!(host.linked_sources().is_empty());
    press(&mut ui, OPEN);
    assert_ne!(ui.node(TOKEN).unwrap().control.secure_clear(), clear);
    assert!(!ui.input(CONNECT, Input::Activate), "the token was kept");
}

#[test]
fn settings_sharing_forgets_the_link_a_changed_destination_replaces() {
    let (mut ui, host) = open(1100., saved(&[2, 3]), &[2, 3]);
    *host.replaced.lock().expect("replaced") = Some(Uuid::from_u128(2));
    press(&mut ui, OPEN);
    type_token(&mut ui);
    press(&mut ui, CONNECT);
    run(&mut ui);
    run(&mut ui);
    assert_eq!(host.calls(), ["link ", "unlink 2"]);
    assert_eq!(
        links(&ui),
        json!({
            "hosts": [record(3), record(1)],
            "pending_runs": [{"host": Uuid::from_u128(3), "run": 3}],
            "future": true,
        })
    );
}

#[test]
fn settings_sharing_disconnects_only_the_chosen_computer() {
    let (mut ui, host) = open(650., saved(&[1, 2]), &[1, 2]);
    assert_eq!(named(&ui, "environment-linked-detail"), "2 computers");
    press(&mut ui, LEAVE);
    assert_eq!(ui.take_focus(), Some(KEEP));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(LEAVE));
    press(&mut ui, LEAVE);
    assert!(ui.input(CHOICES, Input::Open(1)));
    assert_eq!(
        named(&ui, "environment-unlink-name"),
        "Orchard 2 (https://orchard-2.invalid)"
    );
    ui.take_focus();
    *host.refuse.lock().expect("refusal") = Some("The keychain is locked.");
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert_eq!(ui.take_focus(), Some(KEEP));
    assert_eq!(links(&ui), json!(saved(&[1, 2]).links), "still linked");
    press(&mut ui, CONFIRM);
    run(&mut ui);
    assert_eq!(host.calls(), ["unlink 2"; 2]);
    assert_eq!(links(&ui), json!(saved(&[1]).links));
    assert_eq!(ui.take_focus(), Some(OPEN));
    press(&mut ui, LEAVE);
    assert!(ui.node(CHOICES).is_none(), "one computer needs no list");
}

#[test]
fn settings_sharing_leaves_unreadable_records_and_unavailable_projects_alone() {
    let unreadable = Saved {
        favorites: None,
        links: None,
    };
    let (mut ui, host) = open(1100., unreadable, &[1]);
    for key in [FAVORITES, OPEN, LEAVE] {
        assert!(ui.node(key).is_none(), "{key} would replace the record");
    }
    ui.dispatch(act(Change::Favorites));
    ui.dispatch(act(Change::Open));
    assert!(ui.node(TOKEN).is_none());
    assert!(host.calls().is_empty());

    let mut sidebar = Sidebar::fixture();
    sidebar.dock.environments.host = Some(Arc::new(Fake::default()));
    let mut ui = Session::new(sidebar, 1100., 720.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui.dispatch(edit(Edit::Section(ENVIRONMENTS)));
    finish(&mut ui);
    ui.dispatch(act(Change::Open));
    for key in [FAVORITES, OPEN, TOKEN] {
        assert!(ui.node(key).is_none(), "{key} has no service behind it");
    }
}
