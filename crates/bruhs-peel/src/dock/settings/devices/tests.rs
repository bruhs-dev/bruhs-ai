use super::*;
use bruhs_models::environment_parity::SimlockLease;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    access: Mutex<LocalToolsSnapshot>,
    devices: Mutex<DeviceInventory>,
    pool: Mutex<SimlockPoolSnapshot>,
    changes: Mutex<Vec<String>>,
}

impl Host for Fake {
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        Ok(self.access.lock().expect("device fixture").clone())
    }
    fn set_grant(&self, request: GrantRequest, revoke: Option<&str>) -> Result<(), String> {
        assert_eq!(request.scope, ToolScope::Devices);
        let mut tools = self.access.lock().expect("device fixture");
        if let Some(id) = revoke {
            assert_eq!(id, "orchard");
            tools.grants.retain(|g| g.id != id);
        } else {
            tools.grants.push(ToolGrant {
                id: "orchard".into(),
                principal: request.principal,
                scope: request.scope,
            });
        }
        drop(tools);
        self.changes
            .lock()
            .expect("expected fixture result")
            .push(if revoke.is_some() { "revoke" } else { "grant" }.into());
        Ok(())
    }
    fn inventory(&self, grant: &str) -> Result<DeviceInventory, String> {
        assert_eq!(grant, "orchard");
        Ok(self.devices.lock().expect("device fixture").clone())
    }
    fn power(&self, cmd: DeviceCommand) -> Result<(), String> {
        assert_eq!(cmd.grant_id, "orchard");
        assert_eq!(cmd.platform, DevicePlatform::Ios);
        assert_eq!(cmd.device_id, "iphone");
        assert!(matches!(cmd.command, DeviceAction::Boot));
        self.changes
            .lock()
            .expect("device fixture")
            .push("start".into());
        self.devices.lock().expect("device fixture").devices[0].state = "Booted".into();
        Ok(())
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        Ok(self.pool.lock().expect("device fixture").clone())
    }
    fn remote(&self, change: Remote) -> Result<Option<SimlockProbeResult>, String> {
        let mut reply = None;
        let mut pool = self.pool.lock().expect("device fixture");
        let verb = match change {
            Remote::Policy(value) => {
                pool.policy = value;
                "policy"
            }
            Remote::Add(h) => {
                pool.hosts.push(h);
                "add"
            }
            Remote::Remove(id) => {
                pool.hosts.retain(|h| h.id != id);
                "remove"
            }
            Remote::Probe(id) => {
                reply = Some(SimlockProbeResult {
                    host_id: id,
                    reachable: true,
                    status_code: Some(200),
                    latency_ms: Some(4),
                    detail: "fixture".into(),
                });
                "probe"
            }
            Remote::Release(id) => {
                pool.active_leases.retain(|l| l.lease_id != id);
                "release"
            }
        };
        drop(pool);
        self.changes
            .lock()
            .expect("device fixture")
            .push(verb.into());
        Ok(reply)
    }
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}")
}
fn run(ui: &mut Session<Sidebar>, key: Key) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(job.run().expect("expected fixture result")));
}
fn choose(ui: &mut Session<Sidebar>, key: Key, index: usize) {
    let Control::List { rows, .. } = &ui.node(key).expect("expected fixture result").control else {
        panic!("missing list")
    };
    let id = rows.items()[index].id;
    assert!(ui.input(key, Input::Open(id)));
}
fn open(readonly: bool, labs: bool) -> (Session<Sidebar>, Arc<Fake>) {
    let host = Arc::new(Fake::default());
    let mut sidebar = crate::chat::build(
        "Orchard".into(),
        None,
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    sidebar.dock.devices = Some(host.clone());
    sidebar.dock.simlock_hosts = labs;
    sidebar.dock.maintenance.loaded = true;
    sidebar.dock.labs.flags = Some(Default::default());
    if readonly {
        sidebar.dock.library.source = Some("readonly".into())
    }
    let mut ui = Session::new(sidebar, 1100., 820.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-browser", Input::Down));
    assert_eq!(ui.take_focus(), Some("settings-devices"));
    press(&mut ui, "settings-devices");
    run(&mut ui, READ);
    (ui, host)
}
fn confirm(ui: &mut Session<Sidebar>) {
    assert!(ui.node("device-review").is_some());
    press(ui, "device-confirm");
    run(ui, WRITE);
}

fn inventory(ui: &mut Session<Sidebar>, host: &Fake) {
    host.devices.lock().expect("device fixture").devices = vec![
        Device {
            id: "iphone".into(),
            name: "Test phone".into(),
            platform: DevicePlatform::Ios,
            state: "Shutdown".into(),
        },
        Device {
            id: "physical".into(),
            name: "Android".into(),
            platform: DevicePlatform::Android,
            state: "device".into(),
        },
    ];
    press(ui, ACCESS);
    assert!(ui.dismiss_dialog());
    assert!(host.changes.lock().expect("device fixture").is_empty());
    press(ui, ACCESS);
    confirm(ui);
    press(ui, SCAN);
    run(ui, READ);
}

#[test]
fn simulator_power_only_runs_for_a_still_matching_device_and_grant() {
    for change in ["none", "device", "grant"] {
        let (mut ui, host) = open(false, false);
        inventory(&mut ui, &host);
        choose(&mut ui, LIST, 1);
        assert!(ui.node("device-power").is_none());
        choose(&mut ui, LIST, 0);
        press(&mut ui, "device-power");
        press(&mut ui, "device-confirm");
        match change {
            "device" => {
                host.devices.lock().expect("device fixture").devices[0].state = "Booted".into()
            }
            "grant" => host.access.lock().expect("device fixture").grants.clear(),
            _ => {}
        }
        run(&mut ui, WRITE);
        if change == "none" {
            assert!(ui.node("device-list").is_some());
            press(&mut ui, ACCESS);
            confirm(&mut ui);
            assert_eq!(
                *host.changes.lock().expect("device fixture"),
                ["grant", "start", "revoke"]
            );
        } else {
            assert!(ui.node("device-error").is_some());
            assert_eq!(*host.changes.lock().expect("device fixture"), ["grant"]);
        }
        assert!(ui.node(LIST).is_none());
    }
}

#[test]
fn closing_preferences_before_a_queued_grant_reaches_the_host_preserves_denial() {
    let (mut ui, host) = open(false, false);
    press(&mut ui, ACCESS);
    press(&mut ui, "device-confirm");
    assert!(ui.dismiss_dialog());
    run(&mut ui, WRITE);
    assert!(host.changes.lock().expect("device fixture").is_empty());
}

#[test]
fn simlock_policy_add_probe_release_and_remove_are_reviewed_separately() {
    let (mut ui, host) = open(false, true);
    press(&mut ui, "device-manage");
    press(&mut ui, POLICY);
    choose(&mut ui, "device-policy-options", 1);
    confirm(&mut ui);
    assert_eq!(
        host.pool().expect("expected fixture result").policy,
        DeviceAccessPolicy::ThreadOnly
    );
    press(&mut ui, "device-add");
    assert!(ui.input("device-label", Input::Edit("Farm".into())));
    for origin in [
        "https://user@lab.invalid",
        "http://lab.invalid/path",
        "https://lab.invalid?x=y",
    ] {
        assert!(ui.input("device-origin", Input::Edit(origin.into())));
        press(&mut ui, "device-save");
        assert!(ui.node("device-error").is_some());
    }
    assert!(ui.input("device-origin", Input::Edit("https://lab.invalid".into())));
    press(&mut ui, "device-save");
    confirm(&mut ui);
    choose(&mut ui, POOL, 0);
    press(&mut ui, "device-probe");
    confirm(&mut ui);
    let id = host.pool().expect("expected fixture result").hosts[0].id;
    host.pool
        .lock()
        .expect("device fixture")
        .active_leases
        .push(SimlockLease {
            host_id: id,
            lease_id: Uuid::new_v4(),
            device_id: "phone".into(),
            platform: DevicePlatform::Ios,
            host_label: "Farm".into(),
            thread_id: "thread".into(),
            acquired_at_ms: 5,
            expires_at_ms: 50,
        });
    press(&mut ui, "device-refresh");
    run(&mut ui, READ);
    choose(&mut ui, POOL, 1);
    press(&mut ui, "device-release");
    confirm(&mut ui);
    choose(&mut ui, POOL, 0);
    press(&mut ui, "device-remove");
    confirm(&mut ui);
    assert_eq!(
        *host.changes.lock().expect("device fixture"),
        ["policy", "add", "probe", "release", "remove"]
    );
}
#[test]
fn changed_remote_configuration_aborts_a_reviewed_decision() {
    let (mut ui, host) = open(false, false);
    assert!(ui.node("device-manage").is_none());
    host.pool.lock().expect("device fixture").policy = DeviceAccessPolicy::Persistent;
    press(&mut ui, "device-refresh");
    run(&mut ui, READ);
    press(&mut ui, "device-manage");
    press(&mut ui, POLICY);
    choose(&mut ui, "device-policy-options", 3);
    host.pool.lock().expect("device fixture").policy = DeviceAccessPolicy::ThreadOnly;
    confirm(&mut ui);
    assert!(ui.node("device-error").is_some());
    assert!(host.changes.lock().expect("device fixture").is_empty());
}
#[test]
fn read_only_preferences_never_offer_grants_or_pool_changes() {
    let (mut ui, host) = open(true, true);
    for key in [ACCESS, SCAN] {
        assert!(!ui.input(key, Input::Activate))
    }
    press(&mut ui, "device-manage");
    for key in [POLICY, "device-add"] {
        assert!(!ui.input(key, Input::Activate))
    }
    assert!(host.changes.lock().expect("device fixture").is_empty());
}

#[test]
fn labs_routes_to_the_pool_only_when_simlock_is_enabled_and_preserves_the_settings_origin() {
    for enabled in [true, false] {
        let (mut ui, host) = open(false, enabled);
        press(&mut ui, "settings-labs");
        assert_eq!(ui.node("labs-set-up-simlock-hosts").is_some(), enabled);
        if enabled {
            press(&mut ui, "labs-set-up-simlock-hosts");
            run(&mut ui, READ);
            assert!(ui.node(POLICY).is_some());
            assert!(ui.dismiss_dialog());
        }
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(host.changes.lock().expect("device fixture").is_empty());
    }
}
