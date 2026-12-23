use super::{
    local_inbox::type_field,
    mac::{
        control, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{backup as model, EpochMs};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    BackupHost, BackupReply, BackupRequest,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::NSEventModifierFlags as Mod;
use objc2_foundation::NSObjectProtocol;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const ID: &str = "0123456789abcdef0123456789abcdef";
#[derive(Clone, Default)]
struct Synthetic(Arc<AtomicUsize>);
impl BackupHost for Synthetic {
    fn call(&self, request: BackupRequest) -> Result<BackupReply, String> {
        match request {
            BackupRequest::Overview => {
                let date = EpochMs::new(1_800_000_000_000).expect("fixture clock");
                let staged = (self.0.load(Ordering::SeqCst) == 0).then(|| model::StagedRestore {
                    preview: model::RestorePreview {
                        id: ID.into(),
                        made_at_ms: date,
                        app_version: "0.1.0".into(),
                        bytes: 1_800_000,
                        counts: model::BackupCounts {
                            bruhs: 3,
                            files: 810,
                            ..Default::default()
                        },
                        has_audio: true,
                        has_keychain: true,
                        ..Default::default()
                    },
                });
                let data = model::BackupOverview {
                    supported: true,
                    staged,
                    keychain_items: 12,
                    sizes: model::BackupSizes {
                        audio_bytes: 14_000_000,
                        ..Default::default()
                    },
                    pre_restores: vec![model::PreRestoreInfo {
                        stamp: "2026-12-21-1200-12ab".into(),
                        made_at_ms: date,
                        bytes: 5_000_000,
                    }],
                    ..Default::default()
                };
                Ok(BackupReply::Overview(Box::new(data), Default::default()))
            }
            BackupRequest::Discard(id) if id == ID => {
                assert_eq!(self.0.fetch_add(1, Ordering::SeqCst), 0);
                Ok(BackupReply::Changed)
            }
            _ => panic!("Unexpected backup mutation"),
        }
    }
    fn relaunch(&self) -> Result<(), String> {
        unreachable!()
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
            "backup-replace",
            "backup-keep",
            "backup-discard",
            "backup-password",
            "backup-delete",
            "backup-confirm",
            "backup-delete",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "bruhsbak");
                enter(w);
            }
            2 => {
                capture("preview");
                press(w, "backup-replace");
            }
            3 => {
                capture("replace");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "backup-keep")));
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            4 => {
                assert_eq!(self.host.0.load(Ordering::SeqCst), 0);
                press(w, "backup-discard");
            }
            5 => {
                for key in ["backup-password", "backup-again"] {
                    assert!(control(w, key).isKindOfClass(objc2::class!(NSSecureTextField)));
                }
                capture("make");
                let delete = control(w, "backup-delete");
                delete.scrollRectToVisible(delete.bounds());
            }
            6 => {
                capture("kept");
                press(w, "backup-delete");
            }
            7 => {
                capture("delete");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            8 => press(w, "settings-close"),
            9 => {
                assert_eq!(self.host.0.load(Ordering::SeqCst), 1);
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Backup stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(125)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Backup step");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Backup settings passed");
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
        .with_backup(host.clone())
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
