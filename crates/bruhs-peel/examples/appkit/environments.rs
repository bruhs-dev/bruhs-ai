use super::{
    local_inbox::type_field,
    mac::{
        enter, find_control, press, save_view, schedule_driver, send_key, shortcut, test_window,
    },
};
use bruhs_models::remote_hosts::{
    RemoteHost, RemoteHostCommand as Command, RemoteHostSnapshot as Snapshot,
    RemoteHostState as Status,
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    EnvironmentHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::NSEventModifierFlags as Mod;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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

struct Scene {
    _root: bruhs_os::temp::TempDir,
    host: Synthetic,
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
            2 => {
                capture("empty");
                press(w, "environment-add");
            }
            3 => {
                type_field(w, "environment-name", "Orchard");
                type_field(w, "environment-host", "bad alias");
                press(w, "environment-save");
            }
            4 => {
                capture("invalid");
                type_field(w, "environment-host", "ada@orchard");
                press(w, "environment-save");
            }
            5 => {
                capture("saved");
                press(w, "environment-connect");
            }
            6 => {
                capture("connected");
                assert!(find_control(w, "environment-remove").is_none());
                press(w, "environment-open");
            }
            7 => {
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
            8 => press(w, "environment-remove"),
            9 => {
                capture("review");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            10 => press(w, "environment-remove"),
            11 => press(w, "environment-confirm"),
            12 => {
                if find_control(w, "environment-remove").is_some() {
                    return Some(step);
                }
                press(w, "settings-close");
            }
            13 => {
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
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_environments(host.clone())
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
            dir,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
