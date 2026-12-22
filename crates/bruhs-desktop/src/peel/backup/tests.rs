use super::*;
use bruhs_mock_http::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::backup::{
    BackupJob, BackupOptions, JobState, PreRestoreInfo, RestorePreview, StagedRestore,
};
use serde_json::json;

const ID: &str = "0123456789abcdef0123456789abcdef";
const STAMP: &str = "2026-12-21-1200-12ab";

fn client(server: &MockServer) -> ServerClient {
    ServerClient::new(server.uri(), server.uri())
        .expect("mock HTTP client")
        .local_owner_client()
        .expect("local fixture address")
}

#[test]
fn settings_backup_refuses_remote_or_path_based_endpoints() {
    for url in ["https://example.invalid", "http://127.0.0.1:3000/untrusted"] {
        assert!(ServerClient::new(url, url)
            .unwrap()
            .local_owner_client()
            .is_err());
    }
}

#[tokio::test]
async fn settings_backup_rechecks_the_reviewed_copy_before_each_destructive_call() {
    let server = MockServer::start().await;
    let client = client(&server);
    let mut preview = RestorePreview {
        id: ID.into(),
        bytes: 1200,
        ..Default::default()
    };
    let mut set = PreRestoreInfo {
        stamp: STAMP.into(),
        bytes: 3700,
        ..Default::default()
    };
    let overview = BackupOverview {
        supported: true,
        staged: Some(StagedRestore {
            preview: preview.clone(),
        }),
        pre_restores: vec![set.clone()],
        ..Default::default()
    };
    Mock::given(method("GET"))
        .and(path("/api/backup"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&overview))
        .expect(6)
        .mount(&server)
        .await;
    for source in [
        RestoreSource::Staged { id: ID.into() },
        RestoreSource::PreRestore {
            stamp: STAMP.into(),
        },
    ] {
        Mock::given(method("POST"))
            .and(path("/api/backup/restore/apply"))
            .and(body_json(ApplyRestore {
                source,
                replace: true,
                from_desktop: true,
            }))
            .respond_with(ResponseTemplate::new(200).set_body_json(model::ApplyAccepted::default()))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("DELETE"))
        .and(path(format!("/api/backup/pre-restore/{STAMP}")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    assert!(matches!(
        execute(&client, Request::Replace(Box::new(preview.clone()))).await,
        Ok(Reply::Accepted)
    ));
    assert!(matches!(
        execute(&client, Request::PutBack(set.clone())).await,
        Ok(Reply::Accepted)
    ));
    assert!(matches!(
        execute(&client, Request::Delete(set.clone())).await,
        Ok(Reply::Changed)
    ));
    set.bytes += 1;
    preview.bytes += 1;
    for request in [
        Request::Replace(Box::new(preview)),
        Request::PutBack(set.clone()),
        Request::Delete(set),
    ] {
        assert!(matches!(
            execute(&client, request).await,
            Err(ServerError::Invalid(model::GONE))
        ));
    }
}

#[tokio::test]
async fn settings_backup_uses_the_owner_header_and_only_hands_a_path_to_the_local_service() {
    let server = MockServer::start().await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let token = root.path().join("owner-fixture");
    let owner = "c".repeat(64);
    std::fs::write(&token, &owner).unwrap();
    let client = client(&server).with_owner_token_file(Some(token));
    let file = root.path().join("none.bruhsbak");
    let password = "synthetic phrase";
    let options = BackupOptions {
        keychain: false,
        audio: false,
        browser_profiles: false,
    };
    let job = BackupJob {
        id: ID.into(),
        state: JobState::Failed {
            message: model::BACKUP_STOPPED.into(),
        },
    };
    for (endpoint, body) in [
        (
            "/api/backup",
            json!({"app":"desktop","destination":file,"overwrite":false,"options":options,"password":password}),
        ),
        (
            "/api/backup/restore",
            json!({"source":{"type":"path","path":file},"password":password}),
        ),
    ] {
        Mock::given(method("POST"))
            .and(path(endpoint))
            .and(header(bruhs_core::owner_token::HEADER, owner.clone()))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(200).set_body_json(&job))
            .expect(1)
            .mount(&server)
            .await;
    }
    for request in [
        Request::Make {
            destination: file.clone(),
            overwrite: false,
            options,
            password: password.into(),
        },
        Request::Open {
            file: file.clone(),
            password: password.into(),
        },
    ] {
        assert!(matches!(execute(&client,request).await,Ok(Reply::Job(answer)) if answer==job));
    }
    assert!(!file.exists());
}

use bruhs_core::{
    backup::{self as core_backup, ApplyOutcome, CreateRequest, RootKey, Roots},
    secrets::SecretStore,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use peel::{App, Control, Input, Key, Session, Shortcut};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

struct DisposableHost {
    backup: core_backup::BackupHost,
    file: PathBuf,
    runtime: Handle,
}

impl BackupHost for DisposableHost {
    fn call(&self, request: Request) -> Result<Reply, String> {
        let host = &self.backup;
        self.runtime.block_on(async {
            Ok(match request {
                Request::Overview => {
                    Reply::Overview(Box::new(host.overview().await), Default::default())
                }
                Request::Make {
                    destination,
                    password,
                    options,
                    overwrite,
                } => {
                    assert_eq!(destination, self.file);
                    assert!(!overwrite && !destination.exists());
                    assert!(!options.keychain && !options.audio && !options.browser_profiles);
                    let request = CreateRequest {
                        destination,
                        options,
                        overwrite,
                        app: BackupApp::Desktop,
                        password: Zeroizing::new(password.into_unprotected()),
                    };
                    Reply::Job(host.start_create(request).await.map_err(|e| e.message())?)
                }
                Request::Open { file, password } => {
                    assert_eq!(file, self.file);
                    assert_eq!(file.canonicalize().unwrap(), file);
                    Reply::Job(
                        host.start_open(file, Zeroizing::new(password.into_unprotected()))
                            .map_err(|e| e.message())?,
                    )
                }
                Request::Job(id) => Reply::Job(host.job(&id).expect("requested backup job")),
                Request::Replace(preview) => {
                    assert_eq!(host.staged().as_ref(), Some(preview.as_ref()));
                    assert!(!host.running());
                    let source = RestoreSource::Staged { id: preview.id };
                    host.check_restore(&source).expect("valid preview");
                    core_backup::schedule(host.roots(), &source, false)
                        .expect("schedule in fixture");
                    Reply::Accepted
                }
                _ => panic!("unexpected backup operation"),
            })
        })
    }

    fn relaunch(&self) -> Result<(), String> {
        panic!("the acceptance test must never start a replacement process")
    }
}

fn press(ui: &mut Session<impl App>, key: Key) {
    assert!(ui.input(key, Input::Activate), "activate {key}");
}

fn run(ui: &mut Session<impl App>, key: Key) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|work| work.key() == Some(key))
        .unwrap_or_else(|| panic!("expected {key}"));
    assert!(ui.complete(request.run().expect("active backup request")));
}

fn finish_job(ui: &mut Session<impl App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    run(ui, "backup-request");
    while ui.node("backup-job").is_some() {
        assert!(Instant::now() < deadline, "backup job timed out");
        std::thread::sleep(Duration::from_millis(20));
        run(ui, "backup-poll");
        run(ui, "backup-request");
    }
}

fn pick(ui: &mut Session<impl App>, file: &Path) {
    let prompt = ui.take_file_prompt().expect("backup picker");
    assert!(ui.complete(
        prompt
            .finish(Ok(vec![file.to_owned()]))
            .expect("active picker")
    ));
}

fn displayed(ui: &Session<impl App>, key: Key) -> String {
    match &ui
        .node(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .control
    {
        Control::Document { text, .. } => text.text(),
        control => control.name().to_owned(),
    }
}

fn make_then_preview(
    ui: &mut Session<impl App>,
    file: &Path,
    host: &core_backup::BackupHost,
) -> RestorePreview {
    const PASSWORD: &str = "temporary orchard fixture phrase";
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(ui, "settings-backup");
    run(ui, "backup-request");
    press(ui, "backup-keychain");
    press(ui, "backup-audio");
    for key in ["backup-password", "backup-again"] {
        assert!(ui.input(key, Input::Secret(PASSWORD.into())));
    }
    press(ui, "backup-make");
    pick(ui, file);
    finish_job(ui);
    assert!(
        file.is_file(),
        "Make failed while the workspace was open: {}",
        displayed(ui, "backup-notice")
    );
    run(ui, "backup-request");
    assert!(displayed(ui, "backup-notice").contains("Orchard.bruhsbak"));
    assert!(fs::metadata(file).expect("created backup").len() > 0);
    assert!(!ui.input("backup-make", Input::Activate));

    let roots = host.roots();
    write_workspace(roots, TODAY);
    press(ui, "backup-choose");
    pick(ui, file);
    assert_eq!(displayed(ui, "backup-file"), "Orchard.bruhsbak");
    assert!(ui.input(
        "backup-unlock",
        Input::Secret("wrong fixture phrase".into())
    ));
    ui.take_announcements();
    press(ui, "backup-open");
    finish_job(ui);
    assert_eq!(ui.take_announcements(), [model::WRONG_PASSWORD]);
    assert_eq!(ui.take_focus(), Some("backup-unlock"));
    assert_eq!(displayed(ui, "backup-notice"), model::WRONG_PASSWORD);
    assert!(!ui.input("backup-open", Input::Activate));
    assert!(ui.node("backup-preview").is_none());
    assert!(host.staged().is_none());
    assert!(core_backup::pending(roots).is_none());

    assert!(ui.input("backup-unlock", Input::Secret(PASSWORD.into())));
    press(ui, "backup-open");
    finish_job(ui);
    assert!(ui.node("backup-notice").is_none());
    assert_eq!(ui.take_focus(), Some("backup-discard"));
    let preview = host.staged().expect("checked archive");
    assert_eq!(preview.made_on, BackupApp::Desktop);
    assert!(!preview.has_keychain && !preview.has_audio && !preview.has_browser_profiles);
    let contents = displayed(ui, "backup-preview");
    for (name, value) in model::preview_facts(&preview, env!("CARGO_PKG_VERSION")) {
        assert!(
            contents.contains(name) && contents.contains(&value),
            "preview omitted {name}"
        );
    }
    preview
}

const BACKED_UP: (&[u8], &[u8]) = (
    b"Orchard\nBefore the storm\n",
    br#"{"threads":[],"orchard":1}"#,
);
const TODAY: (&[u8], &[u8]) = (
    b"Orchard\nAfter the storm\n",
    br#"{"threads":[],"orchard":2}"#,
);
const NOTE: &str = "notes/orchard.txt";
const STATE: &str = "desktop-state.json";

fn write_workspace(roots: &Roots, data: (&[u8], &[u8])) {
    fs::write(roots.core.join(NOTE), data.0).unwrap();
    fs::write(roots.desktop.join(STATE), data.1).unwrap();
}

fn assert_workspace(core: &Path, desktop: &Path, data: (&[u8], &[u8])) {
    assert_eq!(fs::read(core.join(NOTE)).unwrap(), data.0);
    assert_eq!(fs::read(desktop.join(STATE)).unwrap(), data.1);
}

#[test]
fn settings_backup_makes_retries_reviews_then_restores_only_after_confirmation() {
    const CHILD: &str = "BRUHS_BACKUP_ACCEPTANCE_CHILD";
    if env::var_os(CHILD).is_none() {
        let root = bruhs_os::temp::tempdir().unwrap();
        let home = root.path().canonicalize().unwrap();
        let name = concat!(
            module_path!(),
            "::settings_backup_makes_retries_reviews_then_restores_only_after_confirmation"
        );
        let result = Command::new(env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env_clear()
            .current_dir(&home)
            .env(CHILD, "1")
            .env("HOME", &home)
            .env("CFFIXED_USER_HOME", &home)
            .env("TMPDIR", &home)
            .output()
            .expect("run isolated settings test");
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed; 0 failed"),
            "{stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    assert_eq!(
        env::current_dir().unwrap(),
        PathBuf::from(env::var_os("HOME").unwrap())
    );
    assert!(env::var_os("BRUHS_REACTIVE_DB").is_none());
    let dir = bruhs_os::temp::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    let core = home.join("core");
    let roots = Roots::new(home.clone(), core.clone(), home.join("desktop"), core);
    let project = home.join("Orchard");
    fs::create_dir_all(roots.core.join("notes")).unwrap();
    fs::create_dir(&roots.desktop).unwrap();
    fs::create_dir(&project).unwrap();
    let file = base.join("Orchard.bruhsbak");
    for path in [
        &roots.home,
        &roots.core,
        &roots.config,
        &roots.desktop,
        &project,
    ] {
        assert!(path.starts_with(&base));
        assert_eq!(path.canonicalize().unwrap(), *path);
        assert!(!file.starts_with(path));
    }
    write_workspace(&roots, BACKED_UP);
    let store = SecretStore::in_memory();
    let host = core_backup::BackupHost::new(roots.clone(), store.clone())
        .for_tests(false)
        .with_env(|_| None);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let workspace = roots.desktop.join(STATE);
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_backup(DisposableHost {
            backup: host.clone(),
            file: file.clone(),
            runtime: runtime.handle().clone(),
        })
        .with_desktop_workspace(workspace.clone())
        .with_live_store(workspace);
    let app = desktop_with_files(
        Some(&roots.desktop),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )
    .unwrap();
    let mut ui = Session::new(app, 1152., 814.);
    ui.take_requests();
    assert!(
        matches!(
            bruhs_os::state_file::OwnerLease::acquire(&roots.desktop.join(STATE), "backup probe"),
            Err(bruhs_os::state_file::SaveError::Busy)
        ),
        "the desktop must own its workspace throughout Make"
    );
    let preview = make_then_preview(&mut ui, &file, &host);
    press(&mut ui, "backup-replace");
    assert_eq!(ui.take_focus(), Some("backup-keep"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("backup-discard"));
    assert!(ui.node("backup-confirm").is_none());
    assert!(ui.take_requests().is_empty());
    assert!(core_backup::pending(&roots).is_none());
    assert_eq!(host.staged().as_ref(), Some(&preview));
    assert_workspace(&roots.core, &roots.desktop, TODAY);

    press(&mut ui, "backup-replace");
    press(&mut ui, "backup-confirm");
    run(&mut ui, "backup-request");
    assert_eq!(displayed(&ui, "backup-pending"), model::STOPPING);
    assert_eq!(
        core_backup::pending(&roots).unwrap().source,
        RestoreSource::Staged { id: preview.id }
    );
    assert!(ui
        .take_requests()
        .iter()
        .any(|r| r.key() == Some("backup-restart")));
    drop(ui);
    drop(runtime);
    assert_workspace(&roots.core, &roots.desktop, TODAY);
    assert!(core_backup::pre_restores(&roots).is_empty());
    let ApplyOutcome::Applied(result) =
        core_backup::apply_pending(&roots, &store, None).expect("apply inside temporary workspace")
    else {
        panic!("no pending restore applied");
    };
    assert!(core_backup::pending(&roots).is_none());
    assert_workspace(&roots.core, &roots.desktop, BACKED_UP);
    let kept = core_backup::pre_restores(&roots);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].stamp, result.stamp);
    assert!(model::valid_stamp(&result.stamp));
    let copies = |root| {
        roots
            .backups(root)
            .join(format!("pre-restore-{}", result.stamp))
    };
    assert_workspace(&copies(RootKey::Core), &copies(RootKey::Desktop), TODAY);
}
