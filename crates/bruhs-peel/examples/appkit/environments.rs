use super::{
    local_inbox::type_field,
    mac::{
        control, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::{DeviceCommand, DeviceInventory, GrantRequest, LocalToolsSnapshot},
    logic::keybindings::{default_keybindings, EnvironmentKeybindings, EnvironmentReply},
    remote_hosts::{
        RemoteHost, RemoteHostCommand as Command, RemoteHostSnapshot as Snapshot,
        RemoteHostState as Status,
    },
    Uuid,
};
use bruhs_peel::{
    chat::{
        desktop_with_files,
        devices::{
            self,
            links::{Address, LinkRequest, Linked, Source},
        },
        DesktopServices, FileStore,
    },
    EnvironmentHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::runtime::NSObjectProtocol;
use objc2_app_kit::NSEventModifierFlags as Mod;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub(super) struct Synthetic(Arc<Mutex<(Snapshot, Vec<&'static str>)>>);
impl EnvironmentHost for Synthetic {
    fn manages_access(&self) -> bool {
        true
    }
    fn environments(&self, command: Option<&Command>) -> Result<Snapshot, String> {
        let mut state = self.0.lock().expect("environment fixture");
        let (s, log) = &mut *state;
        match command {
            None => {}
            Some(Command::Save { profile }) => {
                assert_eq!(profile.host, "ada@orchard");
                assert_eq!(profile.name, "Orchard");
                assert_eq!(profile.local_port, 45001);
                assert!(s.hosts.is_empty());
                s.hosts.push(RemoteHost {
                    profile: profile.clone(),
                    state: Status::Disconnected,
                    error: None,
                    local_url: String::new(),
                    connection_id: None,
                    forwarding_socket: None,
                    updated_at_ms: 0,
                });
                log.push("save");
            }
            Some(Command::Connect { id }) => {
                assert_eq!(s.hosts[0].profile.id, *id);
                s.hosts[0].state = Status::Connected;
                log.push("connect");
            }
            Some(Command::Disconnect { id }) => {
                assert_eq!(s.hosts[0].profile.id, *id);
                s.hosts[0].state = Status::Disconnected;
                log.push("disconnect");
            }
            Some(Command::Delete { id }) => {
                assert_eq!(s.hosts[0].profile.id, *id);
                s.hosts.clear();
                log.push("delete");
            }
        }
        let response = s.clone();
        drop(state);
        Ok(response)
    }
    fn open_forward(&self, local_port: u16) -> Result<(), String> {
        assert_eq!(local_port, 45001);
        self.0.lock().expect("environment fixture").1.push("open");
        Ok(())
    }
}

const ADDRESS: &str = "https://orchard.invalid";
const TOKEN: &str = "synthetic-projects-token";

#[derive(Clone, Default)]
struct Computers(Arc<Mutex<Vec<String>>>, Arc<Mutex<bool>>);
impl devices::Host for Computers {
    fn linked_sources(&self) -> Arc<[Source]> {
        let linked = self.0.lock().expect("links");
        let source = |address: &String| Source {
            id: Uuid::from_u128(1),
            title: "Orchard".into(),
            address: address.clone(),
        };
        linked.iter().map(source).collect()
    }
    fn link_projects(&self, request: LinkRequest, pending: Weak<()>) -> Result<Linked, String> {
        assert!(pending.upgrade().is_some());
        assert_eq!(request.token.expose(), TOKEN);
        let Address::Https(address) = request.address else {
            panic!("The form asked for an HTTPS address")
        };
        self.0.lock().expect("links").push(address);
        Ok(Linked {
            record: serde_json::json!({"credential": Uuid::from_u128(1), "name": "Orchard"}),
            replaced: None,
        })
    }
    fn unlink_projects(&self, id: Uuid) -> Result<(), String> {
        assert_eq!(id, Uuid::from_u128(1));
        self.0.lock().expect("links").clear();
        Ok(())
    }
    fn shortcut_sources(&self) -> Arc<[Source]> {
        let linked = self.1.lock().expect("reads");
        linked
            .then(|| Source {
                id: Uuid::from_u128(2),
                title: "Orchard".into(),
                address: ADDRESS.into(),
            })
            .into_iter()
            .collect()
    }
    fn link_shortcuts(&self, request: LinkRequest, _: Weak<()>) -> Result<Linked, String> {
        assert_eq!(request.token.expose(), TOKEN);
        *self.1.lock().expect("reads") = true;
        Ok(Linked {
            record: serde_json::json!({"credential": Uuid::from_u128(2), "name": "Orchard"}),
            replaced: None,
        })
    }
    fn unlink_shortcuts(&self, id: Uuid) -> Result<(), String> {
        assert_eq!(id, Uuid::from_u128(2));
        *self.1.lock().expect("reads") = false;
        Ok(())
    }
    fn read_shortcuts(&self, _: bool) -> Vec<EnvironmentReply> {
        let shared = EnvironmentKeybindings {
            editable: true,
            rules: default_keybindings(),
        };
        vec![(Uuid::from_u128(2), Ok(shared))]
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
    fn remote(&self, _: devices::Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}

struct Scene {
    _root: bruhs_os::temp::TempDir,
    host: Synthetic,
    computers: Computers,
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let ready = [
            "draft",
            "settings-search",
            "environment-link",
            "environment-link-token",
            "environment-unlink",
            "environment-unlink-keep",
            "environment-unlink",
            "environment-unlink-confirm",
            "environment-shortcuts-link",
            "environment-link-token",
            "environment-shortcuts-view-1",
            "keyboard-linked-environments",
            "environment-shortcuts-leave-1",
            "environment-unlink-confirm",
            "environment-add",
            "environment-name",
            "environment-editor-error",
            "environment-connect",
            "environment-open",
            "environment-disconnect",
            "environment-remove",
            "environment-keep",
            "environment-remove",
            "environment-confirm",
            "environment-add",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "SSH alias");
                enter(w);
            }
            2 => press(w, "environment-link"),
            3 => {
                let token = control(w, "environment-link-token");
                assert!(token.isKindOfClass(objc2::class!(NSSecureTextField)));
                type_field(w, "environment-link-address", ADDRESS);
                enter(w);
                type_field(w, "environment-link-token", TOKEN);
                capture("link");
                enter(w);
            }
            4 => {
                capture("linked");
                assert_eq!(*self.computers.0.lock().expect("links"), [ADDRESS]);
                press(w, "environment-unlink");
            }
            5 => {
                capture("disconnect");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            6 => press(w, "environment-unlink"),
            7 => press(w, "environment-unlink-confirm"),
            8 => {
                if find_control(w, "environment-unlink").is_some() {
                    return Some(step);
                }
                assert!(self.computers.0.lock().expect("links").is_empty());
                capture("empty");
                press(w, "environment-shortcuts-link");
            }
            9 => {
                type_field(w, "environment-link-address", ADDRESS);
                enter(w);
                type_field(w, "environment-link-token", TOKEN);
                capture("link-shortcuts");
                enter(w);
            }
            10 => {
                if !*self.computers.1.lock().expect("reads") {
                    return Some(step);
                }
                capture("linked-shortcuts");
                press(w, "environment-shortcuts-view-1");
            }
            11 => {
                capture("linked-keyboard");
                press(w, "keyboard-linked-environments");
            }
            12 => press(w, "environment-shortcuts-leave-1"),
            13 => {
                capture("disconnect-shortcuts");
                press(w, "environment-unlink-confirm");
            }
            14 => {
                if find_control(w, "environment-shortcuts-leave-1").is_some() {
                    return Some(step);
                }
                assert!(!*self.computers.1.lock().expect("reads"));
                press(w, "environment-add");
            }
            15 => {
                type_field(w, "environment-name", "Orchard");
                type_field(w, "environment-host", "bad alias");
                press(w, "environment-save");
            }
            16 => {
                capture("invalid");
                type_field(w, "environment-host", "ada@orchard");
                press(w, "environment-save");
            }
            17 => {
                capture("saved");
                press(w, "environment-connect");
            }
            18 => {
                capture("connected");
                assert!(find_control(w, "environment-remove").is_none());
                press(w, "environment-open");
            }
            19 => {
                if !self
                    .host
                    .0
                    .lock()
                    .expect("environment fixture")
                    .1
                    .contains(&"open")
                {
                    return Some(step);
                }
                press(w, "environment-disconnect");
            }
            20 => press(w, "environment-remove"),
            21 => {
                capture("review");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            22 => press(w, "environment-remove"),
            23 => press(w, "environment-confirm"),
            24 => {
                if find_control(w, "environment-remove").is_some() {
                    return Some(step);
                }
                press(w, "settings-close");
            }
            25 => {
                assert_eq!(
                    self.host.0.lock().expect("environment fixture").1,
                    ["save", "connect", "open", "disconnect", "delete"]
                );
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Environments stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(125)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Environments step");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Environments settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[]}"#)?;
    let host = Synthetic::default();
    let computers = Computers::default();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_environments(host.clone())
        .with_devices(computers.clone())
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            _root: root,
            host,
            computers,
            dir,
            deadline: Instant::now() + Duration::from_secs(20),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
