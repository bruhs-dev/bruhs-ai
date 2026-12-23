use super::{
    local_inbox::type_field,
    mac::{
        enter, find_control, press, save_view, schedule_driver, send_key, shortcut, test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, MaintenanceHost};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::NSEventModifierFlags as Mod;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default, Clone)]
pub(super) struct Fixture(Arc<Mutex<Vec<(u16, u16)>>>, Arc<Mutex<Vec<bool>>>);
impl MaintenanceHost for Fixture {
    fn prevent_idle_sleep(&self) -> Box<dyn FnOnce()> {
        unreachable!("no running turns")
    }
    fn worktree_reuse(&self, enabled: Option<bool>) -> Result<bool, String> {
        let mut edits = self.1.lock().expect("reuse");
        if let Some(on) = enabled {
            edits.push(on);
        }
        Ok(edits.last().copied().unwrap_or(true))
    }
    fn capture_retention(&self, days: Option<u16>) -> Result<u16, String> {
        assert_eq!(days, None);
        Ok(30)
    }
    fn cleanup(&self, logs: u16, captures: u16) -> Result<String, String> {
        self.0.lock().expect("log").push((logs, captures));
        Ok("No expired logs or captures.".into())
    }
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    calls: Fixture,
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
            "settings-delete-expired-logs",
            "settings-log-retention",
            "settings-retention-options",
            "settings-delete-expired-logs",
            "settings-cleanup-cancel",
            "settings-delete-expired-logs",
            "settings-cleanup-confirm",
            "maintenance-status",
            "labs-toggle-worktree-reuse",
            "labs-keep-copies",
            "labs-toggle-worktree-reuse",
            "labs-remove-copies",
            "labs-toggle-worktree-reuse",
            "labs-enable-guest-links",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "log retention");
                enter(w);
            }
            2 => {
                if find_control(w, "maintenance-progress").is_some() {
                    return Some(step);
                }
                capture("maintenance");
                press(w, "settings-keep-awake");
            }
            3 => press(w, "settings-log-retention"),
            4 => {
                capture("retention");
                send_key(w, "\u{f700}", 126, Mod::Function);
                enter(w);
            }
            5 => {
                capture("edited");
                press(w, "settings-delete-expired-logs");
            }
            6 => {
                capture("review");
                press(w, "settings-cleanup-cancel");
            }
            7 => {
                assert!(self.calls.0.lock().expect("calls").is_empty());
                press(w, "settings-delete-expired-logs");
            }
            8 => press(w, "settings-cleanup-confirm"),
            9 => {
                capture("result");
                press(w, "settings-labs");
            }
            10 => {
                capture("labs");
                press(w, "labs-toggle-worktree-reuse");
            }
            11 => {
                capture("labs-remove");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            12 => {
                assert!(self.calls.1.lock().expect("reuse").is_empty());
                press(w, "labs-toggle-worktree-reuse");
            }
            13 => press(w, "labs-remove-copies"),
            14 => {
                assert_eq!(*self.calls.1.lock().expect("reuse"), [false]);
                press(w, "labs-enable-guest-links");
            }
            15 => {
                capture("labs-updated");
                press(w, "settings-close");
            }
            16 => {
                let saved: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("desktop.json")).expect("file"),
                )
                .expect("state");
                if saved["maintenance"]["retention_days"] != 7
                    || saved["labs_flags"]["guest_links"] != false
                {
                    return Some(step);
                }
                assert_eq!(saved["maintenance"]["keep_awake"], true);
                assert_eq!(*self.calls.0.lock().expect("calls"), [(7, 30)]);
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
                "Maintenance stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(110)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Maintenance step");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Maintenance settings passed");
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
    fs::write(
        &path,
        br#"{"threads":[],"maintenance":{"retention_days":14}}"#,
    )?;
    let calls = Fixture::default();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_maintenance(calls.clone())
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
            root,
            dir,
            calls,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
