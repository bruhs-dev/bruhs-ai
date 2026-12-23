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

#[test]
fn backup_failed_open_announces_the_error_and_retries_only_after_a_new_password() {
    struct FailedOpen {
        follow_progress: bool,
        host: Fixture,
    }
    impl BackupHost for FailedOpen {
        fn call(&self, request: Request) -> Result<Reply, String> {
            match request {
                Request::Open { password, .. }
                    if password.expose() == "incorrect sample phrase" =>
                {
                    self.host.record("refused");
                    if self.follow_progress {
                        return Ok(Reply::Job(running()));
                    }
                    Ok(Reply::Job(model::BackupJob {
                        id: ID.into(),
                        state: JobState::Failed {
                            message: model::WRONG_PASSWORD.into(),
                        },
                    }))
                }
                Request::Job(id) if id == ID => Err(model::WRONG_PASSWORD.into()),
                other => self.host.call(other),
            }
        }
        fn relaunch(&self) -> Result<(), String> {
            unreachable!()
        }
    }
    let root = bruhs_os::temp::tempdir().unwrap();
    for follow_progress in [false, true] {
        let mut model = Sidebar::fixture();
        let host = Arc::new(FailedOpen {
            follow_progress,
            host: Fixture {
                overview: Mutex::new(supported()),
                ..Default::default()
            },
        });
        model.dock.backup.host = Some(host.clone());
        let mut ui = Session::new(model, 690., 710.);
        ui.take_requests();
        open(&mut ui);
        press(&mut ui, "backup-choose");
        pick(&mut ui, vec![root.path().join("Orchard.bruhsbak")]);
        ui.take_focus();
        ui.take_announcements();
        secret(&mut ui, "backup-unlock", "incorrect sample phrase");
        press(&mut ui, "backup-open");
        run(&mut ui, "backup-request");
        if follow_progress {
            assert_eq!(ui.take_focus(), Some("backup-cancel-job"));
            assert!(ui.take_announcements().is_empty());
            run(&mut ui, POLL);
            run(&mut ui, "backup-request");
        }
        assert_eq!(
            ui.take_announcements(),
            [model::WRONG_PASSWORD],
            "The failed backup open was silent"
        );
        assert_eq!(ui.take_focus(), Some("backup-unlock"));
        assert!(ui.node("backup-preview").is_none());
        assert!(ui.node("backup-confirm").is_none());
        assert!(ui
            .node("backup-file")
            .unwrap()
            .control
            .name()
            .contains("Orchard.bruhsbak"));
        assert!(
            ui.node("backup-unlock").unwrap().bounds.y < ui.node("backup-notice").unwrap().bounds.y
        );
        assert!(!ui.input("backup-open", Input::Activate));
        assert!(ui.take_requests().is_empty());
        assert_eq!(host.host.calls(), ["refused"]);
        if follow_progress {
            press(&mut ui, "backup-choose");
            pick(&mut ui, vec![root.path().join("Other.bruhsbak")]);
            assert!(ui.node("backup-notice").is_none());
            assert!(!ui.input("backup-open", Input::Activate));
            assert!(ui.take_announcements().is_empty());
            continue;
        }
        secret(&mut ui, "backup-unlock", PASSWORD);
        press(&mut ui, "backup-open");
        run(&mut ui, "backup-request");
        assert_eq!(host.host.calls(), ["refused", "open"]);
        assert!(ui.node("backup-preview").is_some());
        assert!(ui.node("backup-notice").is_none());
        assert!(ui.take_announcements().is_empty());
        assert_eq!(ui.take_focus(), Some("backup-discard"));
    }
}

#[test]
fn backup_review_only_displays_the_selected_name_and_identifies_preview() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    press(&mut ui, "backup-choose");
    pick(
        &mut ui,
        vec![root.path().join("Private").join("Orchard 🍊.bruhsbak")],
    );
    assert_eq!(
        ui.node("backup-file").unwrap().control.name(),
        "Orchard 🍊.bruhsbak",
        "Backup review exposed parent folders"
    );
    assert_eq!(
        ui.node("backup-choose").unwrap().control.name(),
        "Change file"
    );
    assert_eq!(
        ui.node("backup-open").unwrap().control.name(),
        "Preview backup"
    );
    assert!(host.calls().is_empty());
}

#[test]
fn backup_keeps_password_labels_visible_and_actions_aligned() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    press(&mut ui, "backup-choose");
    pick(&mut ui, vec![root.path().join("Orchard.bruhsbak")]);
    for (width, height) in [(1152., 814.), (690., 710.), (395., 460.)] {
        ui.resize(width, height);
        for (key, caption) in [
            ("backup-password", "backup-password-label"),
            ("backup-again", "backup-again-label"),
            ("backup-unlock", "backup-unlock-label"),
        ] {
            secret(&mut ui, key, PASSWORD);
            let input = ui.node(key).unwrap().bounds;
            let title = ui
                .node(caption)
                .expect("A masked field lost its visible label")
                .bounds;
            assert!(title.y + title.height <= input.y + 1.);
            assert!((title.x - input.x).abs() < 1.);
            assert!(input.width >= 100. && input.x + input.width <= width);
        }
        for key in ["backup-open", "backup-make"] {
            let action = ui.node(key).unwrap();
            assert!(action.control.is_enabled());
            assert!(
                (94.0..=160.0).contains(&action.bounds.width),
                "{key}: {:?}",
                action.bounds
            );
        }
    }
    assert!(host.calls().is_empty());
}

#[test]
fn backup_reopens_during_an_inflight_preview_with_the_current_staged_copy() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    press(&mut ui, "backup-choose");
    pick(&mut ui, vec![root.path().join("Orchard.bruhsbak")]);
    secret(&mut ui, "backup-unlock", PASSWORD);
    press(&mut ui, "backup-open");
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("backup-request"))
        .unwrap();
    press(&mut ui, "settings-close");
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-backup");
    assert!(ui.node("backup-loading").is_some());
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("backup-request")));
    let result = pending.run().expect("the original open request");
    let mut current = preview();
    current.id = "b".repeat(ID.len());
    assert_ne!(current.id, ID);
    host.overview.lock().unwrap().staged = Some(model::StagedRestore { preview: current });
    assert!(ui.complete(result));
    let refresh = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("backup-request"))
        .expect("Reopened Backup did not reload the active preview");
    assert!(ui.complete(refresh.run().unwrap()));
    assert!(ui.node("backup-preview").is_some());
    assert!(ui.node("backup-unlock").is_none());
    ui.dispatch(act(Change::Replace(ID.into())));
    assert!(ui.node("backup-confirm").is_none());
    press(&mut ui, "backup-replace");
    assert!(ui.node("backup-confirm").is_some());
    press(&mut ui, "backup-keep");
    assert_eq!(host.calls(), ["open"]);
}

#[test]
fn backup_restore_uses_the_same_content_edge_before_and_after_the_file_picker() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, host) = window(supported());
    press(&mut ui, "backup-choose");
    pick(&mut ui, vec![root.path().join("Archive.bruhsbak")]);
    for (width, height) in [(1152., 814.), (690., 710.), (395., 460.)] {
        ui.resize(width, height);
        let x = ui.node("backup-password").unwrap().bounds.x;
        for key in ["backup-choose", "backup-unlock", "backup-open"] {
            let field = ui.node(key).unwrap().bounds;
            assert!(
                (field.x - x).abs() <= 1.,
                "Restore controls shifted after file selection at {width}: {key}"
            );
            assert!(field.width >= 94. && field.x + field.width <= width);
        }
        let preview = ui.node("backup-open").unwrap().bounds;
        let input = ui.node("backup-unlock").unwrap().bounds;
        assert!(preview.y >= input.y + input.height);
    }
    assert!(host.calls().is_empty());
}

#[test]
fn backup_password_retry_fits_the_restore_card_and_wraps_on_narrow_windows() {
    let mut model = Sidebar::fixture();
    model.dock.overlay = Overlay::Settings("draft");
    model.dock.settings.backup = Some(Box::new(Page {
        overview: Some(Box::new(BackupOverview {
            pre_restores: vec![PreRestoreInfo {
                stamp: STAMP.into(),
                ..Default::default()
            }],
            ..supported()
        })),
        source: Some(PathBuf::from("Archive.bruhsbak")),
        open_error: Some(model::WRONG_PASSWORD.into()),
        ..Default::default()
    }));
    let mut ui = Session::with_scroll_areas(model, 1152., 814.);
    let height = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "settings-backup-scroll")
        .unwrap()
        .viewport
        .height;
    for key in [
        "backup-file",
        "backup-unlock",
        "backup-open",
        "backup-notice",
    ] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(
            bounds.y >= 0. && bounds.y + bounds.height <= height,
            "Backup retry clipped {key} at {height}: {bounds:?}"
        );
    }
    let wide = ui.node("backup-notice").unwrap().bounds;
    assert!(wide.y >= ui.node("backup-open").unwrap().bounds.y + 32.);
    ui.resize(395., 460.);
    let wrapped = ui.node("backup-notice").unwrap();
    assert_eq!(wrapped.control.name(), model::WRONG_PASSWORD);
    assert!(wrapped.bounds.height > wide.height);
    assert!(wrapped.bounds.y + wrapped.bounds.height <= ui.node("backup-kept").unwrap().bounds.y);
}
