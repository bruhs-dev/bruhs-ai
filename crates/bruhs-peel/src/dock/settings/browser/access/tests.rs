use super::*;
use crate::dock::settings::devices::Remote;
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::{DeviceCommand, DeviceInventory, LocalToolsSnapshot},
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    grants: Mutex<Vec<ToolGrant>>,
    failing: Mutex<bool>,
}

impl Host for Fake {
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        if *self.failing.lock().expect("fixture") {
            return Err("The server is not running.".into());
        }
        Ok(LocalToolsSnapshot {
            grants: self.grants.lock().expect("fixture").clone(),
            ..Default::default()
        })
    }
    fn set_grant(&self, request: GrantRequest, revoke: Option<&str>) -> Result<(), String> {
        let mut grants = self.grants.lock().expect("fixture");
        match revoke {
            Some(id) => grants.retain(|grant| grant.id != id),
            None => grants.push(ToolGrant {
                id: "orchard".into(),
                principal: request.principal,
                scope: request.scope,
            }),
        }
        drop(grants);
        Ok(())
    }
    fn inventory(&self, _: &str) -> Result<DeviceInventory, String> {
        unreachable!("the Browser page scans no devices")
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        unreachable!("the Browser page changes no devices")
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        unreachable!("the Browser page reads no simulators")
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!("the Browser page changes no simulators")
    }
}

fn open(host: Option<Arc<Fake>>, readonly: bool) -> Session<Sidebar> {
    let mut sidebar = crate::chat::build(
        "Orchard".into(),
        None,
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    sidebar.dock.devices = host.map(|host| host as Arc<dyn Host>);
    if readonly {
        sidebar.dock.library.source = Some("readonly".into());
    }
    let mut ui = Session::new(sidebar, 1100., 820.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    ui
}

fn finish(ui: &mut Session<Sidebar>, key: Key) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(job.run().expect("a reply")));
}

fn state(ui: &Session<Sidebar>) -> (bool, bool) {
    let node = ui.node(SWITCH).expect("Agent browser access is missing");
    let Control::Button { enabled, .. } = &node.control else {
        panic!("access is not a switch")
    };
    (node.control.toggled().expect("a switch"), *enabled)
}

fn words(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Label { text, .. } = &ui.node(key).expect("a label").control else {
        panic!("{key} is not a label")
    };
    text.to_string()
}

#[test]
fn agent_browser_access_starts_off_and_only_changes_this_thread() {
    let host = Arc::new(Fake::default());
    let other = |scope, principal: &str| ToolGrant {
        id: format!("{principal}-{scope:?}"),
        principal: principal.into(),
        scope,
    };
    host.grants
        .lock()
        .expect("fixture")
        .push(other(ToolScope::Browser, "someone-else"));
    let mut ui = open(Some(host.clone()), false);
    assert_eq!(state(&ui), (false, false), "unknown access cannot change");
    assert!(ui.node("browser-links").expect("links").bounds.y < ui.node(SWITCH).unwrap().bounds.y);
    assert!(
        ui.node(SWITCH).unwrap().bounds.y < ui.node("browser-profiles").expect("profiles").bounds.y
    );
    finish(&mut ui, LOAD);
    assert_eq!(state(&ui), (false, true), "another thread's access leaked");
    assert!(words(&ui, "browser-access-detail").contains("until you revoke access"));
    let thread = ui.model().current.clone();
    host.grants
        .lock()
        .expect("fixture")
        .push(other(ToolScope::Devices, &thread));
    assert!(ui.input(SWITCH, Input::Activate));
    assert_eq!(state(&ui), (false, false));
    finish(&mut ui, SAVE);
    assert_eq!(state(&ui), (true, true));
    assert!(host
        .grants
        .lock()
        .expect("fixture")
        .iter()
        .any(|grant| grant.scope == ToolScope::Browser && grant.principal == thread));
    assert!(ui.input(SWITCH, Input::Activate));
    finish(&mut ui, SAVE);
    assert_eq!(state(&ui), (false, true));
    assert_eq!(host.grants.lock().expect("fixture").len(), 2);
}

#[test]
fn a_changed_or_failing_host_never_reports_access_it_did_not_give() {
    let host = Arc::new(Fake::default());
    let mut ui = open(Some(host.clone()), false);
    finish(&mut ui, LOAD);
    host.grants.lock().expect("fixture").push(ToolGrant {
        id: "elsewhere".into(),
        principal: ui.model().current.clone(),
        scope: ToolScope::Browser,
    });
    assert!(ui.input(SWITCH, Input::Activate));
    finish(&mut ui, SAVE);
    assert_eq!(state(&ui), (false, false));
    assert_eq!(words(&ui, "tool-settings-error"), STALE);
    assert_eq!(host.grants.lock().expect("fixture").len(), 1);
    *host.failing.lock().expect("fixture") = true;
    assert!(ui.input(RETRY, Input::Activate));
    finish(&mut ui, LOAD);
    assert_eq!(
        words(&ui, "tool-settings-error"),
        "The server is not running."
    );
    *host.failing.lock().expect("fixture") = false;
    assert!(ui.input(RETRY, Input::Activate));
    finish(&mut ui, LOAD);
    assert_eq!(state(&ui), (true, true));
    assert!(ui.node("tool-settings-error").is_none());
}

#[test]
fn leaving_the_page_stops_a_change_and_read_only_work_cannot_start_one() {
    let host = Arc::new(Fake::default());
    let mut ui = open(Some(host.clone()), false);
    finish(&mut ui, LOAD);
    assert!(ui.input(SWITCH, Input::Activate));
    let jobs = ui.take_requests();
    assert!(ui.input("settings-close", Input::Activate));
    for job in jobs {
        job.run();
    }
    assert!(host.grants.lock().expect("fixture").is_empty());

    let mut ui = open(Some(host), true);
    finish(&mut ui, LOAD);
    assert_eq!(state(&ui), (false, false));
    assert!(open(None, false).node(SWITCH).is_none());
}
