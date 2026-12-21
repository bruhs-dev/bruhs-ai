use super::*;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

const PASSWORD: &str = "orchard sample phrase";
const ID: &str = "0123456789abcdef0123456789abcdef";
const STAMP: &str = "2026-12-21-1200-12ab";

#[derive(Default)]
struct Fixture {
    overview: Mutex<BackupOverview>,
    calls: Mutex<Vec<&'static str>>,
}

fn running() -> model::BackupJob {
    model::BackupJob {
        id: ID.into(),
        state: JobState::Running {
            done_bytes: 10,
            total_bytes: 100,
            step: model::JobStep::Writing,
        },
    }
}

fn preview() -> RestorePreview {
    RestorePreview {
        id: ID.into(),
        bytes: 7400,
        source_home: "/synthetic".into(),
        app_version: "0.1.0".into(),
        ..Default::default()
    }
}

impl Fixture {
    fn record(&self, call: &'static str) {
        self.calls.lock().expect("backup fixture lock").push(call);
    }
    fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().expect("backup fixture lock").clone()
    }
}
impl BackupHost for Fixture {
    fn call(&self, request: Request) -> Result<Reply, String> {
        Ok(match request {
            Request::Overview => Reply::Overview(
                Box::new(self.overview.lock().expect("backup fixture lock").clone()),
                Default::default(),
            ),
            Request::Make {
                destination,
                password,
                options,
                overwrite,
            } => {
                assert!(password.expose() == PASSWORD);
                assert_eq!(
                    destination.extension().expect("backup extension"),
                    "bruhsbak"
                );
                assert!(!options.keychain);
                assert!(!options.audio);
                assert!(options.browser_profiles);
                self.record(if overwrite { "overwrite" } else { "make" });
                Reply::Job(running())
            }
            Request::Job(id) => {
                assert_eq!(id, ID);
                self.record("poll");
                Reply::Job(model::BackupJob {
                    id,
                    state: JobState::Created {
                        file: model::BackupFile {
                            name: "Orchard.bruhsbak".into(),
                            bytes: 100,
                            path: None,
                            warnings: vec![],
                        },
                    },
                })
            }
            Request::Cancel(id) => {
                assert_eq!(id, ID);
                self.record("cancel");
                Reply::Job(model::BackupJob {
                    id,
                    state: JobState::Failed {
                        message: model::BACKUP_STOPPED.into(),
                    },
                })
            }
            Request::Open { file, password } => {
                assert_eq!(file.file_name().expect("selected file"), "Orchard.bruhsbak");
                assert!(password.expose() == PASSWORD);
                self.record("open");
                Reply::Job(model::BackupJob {
                    id: ID.into(),
                    state: JobState::Opened {
                        preview: Box::new(preview()),
                    },
                })
            }
            Request::Discard(id) => {
                assert_eq!(id, ID);
                self.record("discard");
                self.overview.lock().expect("backup fixture lock").staged = None;
                Reply::Changed
            }
            Request::Replace(stage) => {
                assert_eq!(*stage, preview());
                self.record("replace");
                Reply::Accepted
            }
            Request::Delete(set) => {
                assert_eq!(set.stamp, STAMP);
                self.record("delete");
                self.overview
                    .lock()
                    .expect("backup fixture lock")
                    .pre_restores
                    .clear();
                Reply::Changed
            }
            Request::PutBack(set) => {
                assert_eq!(set.stamp, STAMP);
                self.record("restore");
                return Err(model::NOTHING_TO_PUT_BACK.into());
            }
        })
    }
    fn relaunch(&self) -> Result<(), String> {
        self.record("relaunch");
        Err(model::RESTORE_PENDING.into())
    }
}

fn supported() -> BackupOverview {
    BackupOverview {
        supported: true,
        ..Default::default()
    }
}
fn window(overview: BackupOverview) -> (Session<Sidebar>, Arc<Fixture>) {
    let host = Arc::new(Fixture {
        overview: Mutex::new(overview),
        ..Default::default()
    });
    let mut model = Sidebar::fixture();
    model.dock.backup.host = Some(host.clone());
    let mut ui = Session::new(model, 690., 710.);
    ui.take_requests();
    open(&mut ui);
    (ui, host)
}
fn open(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(ui, "settings-backup");
    run(ui, "backup-request");
}
fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn run(ui: &mut Session<Sidebar>, key: Key) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(request.run().expect("active backup request")));
}
fn pick(ui: &mut Session<Sidebar>, files: Vec<PathBuf>) {
    let prompt = ui.take_file_prompt().expect("backup prompt");
    assert!(ui.complete(prompt.finish(Ok(files)).expect("current picker")));
}
fn secret(ui: &mut Session<Sidebar>, key: Key, text: &str) {
    assert!(ui.input(key, Input::Secret(text.into())), "{key}");
    for node in ui.nodes() {
        match &node.control {
            Control::Field { name, value, .. } => {
                assert!(!name.contains(text) && !value.contains(text))
            }
            other => assert!(!other.name().contains(text)),
        }
    }
}
fn pair(ui: &mut Session<Sidebar>) {
    secret(ui, "backup-password", PASSWORD);
    secret(ui, "backup-again", PASSWORD);
}
fn options(ui: &mut Session<Sidebar>) {
    for key in ["backup-keychain", "backup-audio", "backup-browsers"] {
        press(ui, key);
    }
}

#[test]
fn settings_backup_requires_matching_masked_passwords_and_tracks_job_to_completion() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    options(&mut ui);
    secret(&mut ui, "backup-password", PASSWORD);
    secret(&mut ui, "backup-again", "another demo phrase");
    assert!(!ui.input("backup-make", Input::Activate));
    assert!(ui.take_file_prompt().is_none());
    secret(&mut ui, "backup-again", PASSWORD);
    let clear = ui.node("backup-password").unwrap().control.secure_clear();
    press(&mut ui, "backup-make");
    pick(&mut ui, vec![]);
    assert_ne!(
        ui.node("backup-password").unwrap().control.secure_clear(),
        clear
    );
    assert!(!ui.input("backup-make", Input::Activate));
    pair(&mut ui);
    press(&mut ui, "backup-make");
    pick(&mut ui, vec![root.path().join("Orchard")]);
    run(&mut ui, "backup-request");
    assert!(ui.node("backup-job").is_some());
    run(&mut ui, POLL);
    run(&mut ui, "backup-request");
    run(&mut ui, "backup-request");
    assert_eq!(host.calls(), ["make", "poll"]);
    assert!(ui
        .node("backup-notice")
        .unwrap()
        .control
        .name()
        .contains("Orchard.bruhsbak"));
    assert!(!ui.input("backup-make", Input::Activate));
}

#[test]
fn settings_backup_never_overwrites_the_file_implied_by_an_extension_or_stale_picker() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("Orchard.bruhsbak");
    std::fs::write(&file, b"fixture").unwrap();
    let (mut ui, host) = window(supported());
    options(&mut ui);
    pair(&mut ui);
    press(&mut ui, "backup-make");
    pick(&mut ui, vec![root.path().join("Orchard")]);
    assert_eq!(
        ui.node("backup-notice").unwrap().control.name(),
        model::DESTINATION_EXISTS
    );
    pair(&mut ui);
    press(&mut ui, "backup-make");
    pick(&mut ui, vec![file.clone()]);
    assert_eq!(ui.take_focus(), Some("backup-keep"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("backup-confirm").is_none());
    pair(&mut ui);
    press(&mut ui, "backup-make");
    let prompt = ui.take_file_prompt().expect("backup prompt");
    press(&mut ui, "settings-close");
    open(&mut ui);
    if let Some(reply) = prompt.finish(Ok(vec![file.clone()])) {
        ui.complete(reply);
    }
    assert!(ui.node("backup-confirm").is_none());
    assert!(host.calls().is_empty());
    options(&mut ui);
    pair(&mut ui);
    press(&mut ui, "backup-make");
    pick(&mut ui, vec![file.clone()]);
    press(&mut ui, "backup-confirm");
    run(&mut ui, "backup-request");
    press(&mut ui, "backup-cancel-job");
    run(&mut ui, "backup-request");
    assert_eq!(host.calls(), ["overwrite", "cancel"]);
    assert_eq!(
        ui.node("backup-notice").unwrap().control.name(),
        model::BACKUP_STOPPED
    );
    assert_eq!(std::fs::read(file).unwrap(), b"fixture");
}

#[test]
fn settings_backup_opens_a_preview_then_requires_a_fresh_confirmation_before_restart() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    press(&mut ui, "backup-choose");
    pick(&mut ui, vec![root.path().join("Orchard.bruhsbak")]);
    assert_eq!(ui.take_focus(), Some("backup-unlock"));
    secret(&mut ui, "backup-unlock", PASSWORD);
    press(&mut ui, "backup-open");
    run(&mut ui, "backup-request");
    assert_eq!(ui.take_focus(), Some("backup-discard"));
    assert!(ui.node("backup-preview").is_some());
    assert!(ui.node("backup-unlock").is_none());
    press(&mut ui, "backup-replace");
    assert_eq!(ui.take_focus(), Some("backup-keep"));
    let id = ui
        .model()
        .dock
        .settings
        .backup
        .as_ref()
        .unwrap()
        .review
        .as_ref()
        .unwrap()
        .0;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("backup-discard"));
    press(&mut ui, "backup-replace");
    ui.dispatch(act(Change::Confirm(id)));
    assert!(ui.node("backup-confirm").is_some());
    assert_eq!(host.calls(), ["open"]);
    press(&mut ui, "backup-confirm");
    press(&mut ui, "settings-close");
    run(&mut ui, "backup-request");
    assert_eq!(host.calls(), ["open", "replace"]);
    run(&mut ui, RESTART);
    assert_eq!(host.calls(), ["open", "replace", "relaunch"]);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-backup");
    assert_eq!(
        ui.node("backup-pending").unwrap().control.name(),
        model::RESTORE_PENDING
    );
    assert!(ui.node("backup-make").is_none());
}

#[test]
fn settings_backup_recovers_staged_and_kept_copies_with_separate_cancel_and_delete() {
    let (mut ui, host) = window(BackupOverview {
        staged: Some(model::StagedRestore { preview: preview() }),
        pre_restores: vec![PreRestoreInfo {
            stamp: STAMP.into(),
            ..Default::default()
        }],
        ..supported()
    });
    press(&mut ui, "backup-discard");
    run(&mut ui, "backup-request");
    run(&mut ui, "backup-request");
    press(&mut ui, "backup-put-back");
    press(&mut ui, "backup-keep");
    press(&mut ui, "backup-delete");
    assert!(ui.dismiss_dialog());
    assert_eq!(host.calls(), ["discard"]);
    press(&mut ui, "backup-put-back");
    press(&mut ui, "backup-confirm");
    run(&mut ui, "backup-request");
    assert!(!ui.input("backup-put-back", Input::Activate));
    assert_eq!(host.calls(), ["discard", "restore"]);
    press(&mut ui, "backup-delete");
    press(&mut ui, "backup-confirm");
    run(&mut ui, "backup-request");
    run(&mut ui, "backup-request");
    assert!(ui.node("backup-kept").is_none());
    assert_eq!(host.calls(), ["discard", "restore", "delete"]);
}

#[test]
fn settings_backup_opening_search_forgets_passwords_and_pending_reviews() {
    let (mut ui, host) = window(BackupOverview {
        pre_restores: vec![PreRestoreInfo {
            stamp: STAMP.into(),
            ..Default::default()
        }],
        ..supported()
    });
    pair(&mut ui);
    ui.dispatch(edit(Edit::Find));
    ui.dispatch(edit(Edit::Collapse));
    assert!(!ui.input("backup-make", Input::Activate));
    assert!(ui.take_file_prompt().is_none());
    press(&mut ui, "backup-delete");
    ui.dispatch(edit(Edit::Find));
    ui.dispatch(edit(Edit::Collapse));
    assert!(ui.node("backup-confirm").is_none());
    assert!(host.calls().is_empty());
}

#[test]
fn settings_backup_does_not_offer_mutations_while_a_restart_is_pending() {
    let (ui, host) = window(BackupOverview {
        pending: Some(model::PendingRestore::default()),
        ..supported()
    });
    assert_eq!(
        ui.node("backup-pending").unwrap().control.name(),
        model::RESTORE_PENDING
    );
    assert!(ui.node("backup-password").is_none());
    assert!(ui.node("backup-choose").is_none());
    assert!(host.calls().is_empty());
}
