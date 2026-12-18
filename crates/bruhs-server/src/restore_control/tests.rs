use super::*;
use bruhs_core::backup::test_support::{note, stage_restore, RESTORED, TODAY};
use std::cell::Cell;
use std::time::{Duration, Instant};

struct Fixture {
    _dir: bruhs_os::temp::TempDir,
    roots: Roots,
    store: SecretStore,
}

fn fixture() -> Fixture {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let home = base.join("home");
    let core = home.join("core");
    let roots = Roots {
        home: home.clone(),
        core: core.clone(),
        desktop: home.join("desktop"),
        config: core,
    };
    for folder in [&roots.core, &roots.desktop] {
        std::fs::create_dir_all(folder).unwrap();
    }
    Fixture {
        _dir: dir,
        roots,
        store: SecretStore::in_memory(),
    }
}

/// Holds `path`'s lock until the returned handle is dropped.
fn hold(path: &Path) -> File {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = File::create(path).unwrap();
    file.lock().unwrap();
    file
}

fn applier<'a>(
    fixture: &'a Fixture,
    started: &'a Cell<u32>,
) -> (impl Fn() -> Option<ApplyResult> + 'a, impl Fn() + 'a) {
    let apply = move || Some(apply_pending(&fixture.roots, &fixture.store, None));
    let start = move || started.set(started.get() + 1);
    (apply, start)
}

#[test]
fn the_applier_finishes_then_restarts_the_service() {
    for restart in [true, false] {
        let fixture = fixture();
        stage_restore(&fixture.roots, &fixture.store, restart).unwrap();
        // A server that is still shutting down holds the reactive lock.
        let server = hold(&fixture.roots.core.join("server/reactive.sqlite3.lock"));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            drop(server);
        });
        let started = Cell::new(0);
        let (apply, start) = applier(&fixture, &started);
        let begun = Instant::now();
        let code = Applier::new(&fixture.roots, &apply, &start)
            .run(Duration::from_secs(30), Duration::from_secs(1));
        release.join().unwrap();
        assert_eq!(code, EXIT_DONE);
        assert!(begun.elapsed() >= Duration::from_secs(2));
        assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
        assert_eq!(started.get(), u32::from(restart), "restart {restart}");
        assert!(!restore_waits(&fixture.roots));
    }
}

#[test]
fn the_applier_gives_up_after_its_limit() {
    let fixture = fixture();
    stage_restore(&fixture.roots, &fixture.store, true).unwrap();
    let _server = hold(&fixture.roots.core.join("server/reactive.sqlite3.lock"));
    let started = Cell::new(0);
    let (apply, start) = applier(&fixture, &started);
    let code = Applier::new(&fixture.roots, &apply, &start)
        .run(Duration::from_millis(600), Duration::from_millis(100));
    assert_eq!(code, EXIT_WAITING);
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
    assert_eq!(started.get(), 0);
    assert!(restore_waits(&fixture.roots));
}

#[test]
fn the_applier_leaves_the_parents_lifetime() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let log = base.join("logs/restore.log");
    let open_log = || bruhs_core::backup::open_restore_log(&base).unwrap();
    // Outside systemd: this executable, its own process group, no
    // parent watch, output appended to the log.
    let script = base.join("applier.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"args $*\"\necho \"pgid $(ps -o pgid= -p $$ | tr -d ' ')\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let env: Vec<(OsString, OsString)> = vec![
        ("BRUHS_SECRET_STORE".into(), "file:/keys".into()),
        (EXIT_WITH_PARENT.into(), "1".into()),
        ("XDG_DATA_HOME".into(), "/data".into()),
        ("HOME".into(), "/home".into()),
    ];
    let command = applier_command(&script, Some(open_log()), &env);
    assert_eq!(command.get_program(), script.as_os_str());
    assert!(command
        .get_envs()
        .any(|(key, value)| key == EXIT_WITH_PARENT && value.is_none()));
    let mut command = command;
    let mut child = command.spawn().unwrap();
    let pid = child.id();
    assert!(child.wait().unwrap().success());
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains(&format!("args {RESTORE_APPLY}")), "{text}");
    assert!(text.contains(&format!("pgid {pid}")), "{text}");
    // Under systemd the applier gets a unit of its own, so stopping the
    // service's cgroup doesn't stop it.
    let mut under_systemd = env;
    under_systemd.push((INVOCATION_ID.into(), "abc".into()));
    let command = applier_command(&script, Some(open_log()), &under_systemd);
    assert_eq!(command.get_program(), "systemd-run");
    let args: Vec<_> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert!(args.starts_with(&["--user".into(), "--collect".into()]));
    assert!(args
        .iter()
        .any(|arg| arg.starts_with("--unit=bruhs-restore-")));
    assert!(!args.iter().any(|arg| arg.contains(EXIT_WITH_PARENT)));
    // Names only, never values: the settings and the roots' folders.
    for carried in [
        "--setenv=BRUHS_SECRET_STORE",
        "--setenv=XDG_DATA_HOME",
        "--setenv=HOME",
    ] {
        assert!(args.iter().any(|arg| arg == carried), "{args:?}");
    }
    assert!(!args
        .iter()
        .any(|arg| arg.contains("/keys") || arg.contains("HOME=")));
    assert!(args.ends_with(&[script.display().to_string(), RESTORE_APPLY.into()]));
}

#[test]
fn a_start_opens_no_store_while_a_restore_waits() {
    let fixture = fixture();
    let started = Cell::new(0);
    let (_, start) = applier(&fixture, &started);
    let check = |limit| {
        check_at_start(
            &fixture.roots,
            &fixture.store,
            &start,
            limit,
            Duration::from_millis(100),
        )
    };
    // Nothing waits: the server starts at once.
    assert_eq!(check(Duration::from_secs(5)), None);
    stage_restore(&fixture.roots, &fixture.store, true).unwrap();
    // Another apply holds restore.lock: the server exits without
    // opening anything, the reactive database included (ruling F20 c).
    let restore = hold(&fixture.roots.core.join("backups/restore.lock"));
    assert_eq!(check(Duration::from_millis(600)), Some(EXIT_WAITING));
    assert!(!fixture.roots.core.join("server/reactive.sqlite3").exists());
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
    drop(restore);
    // Free again: this start applies it, and starts the service.
    assert_eq!(check(Duration::from_secs(30)), None);
    assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
    assert_eq!(started.get(), 1);
}

/// Final review B minor: a start that gives up on an erroring restore
/// opens its stores only once no detached applier, which could still
/// swap the data in, runs.
#[test]
fn a_start_never_opens_beside_a_live_applier() {
    let fixture = fixture();
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    let started = Cell::new(0);
    let start = || started.set(started.get() + 1);
    let erroring = || Some(Err(BackupError::Io(std::io::Error::other("not yet"))));
    let check = || {
        start_check(
            &fixture.roots,
            &erroring,
            &start,
            Instant::now() + Duration::from_millis(300),
            Duration::from_millis(100),
        )
    };
    let alive = hold_applier_lock(&fixture.roots).unwrap();
    assert!(applier_alive(&fixture.roots));
    assert!(hold_applier_lock(&fixture.roots).is_none(), "one applier");
    assert_eq!(check(), Some(EXIT_WAITING));
    drop(alive);
    assert!(!applier_alive(&fixture.roots));
    assert_eq!(check(), None);
    assert!(restore_waits(&fixture.roots), "it waits for the next start");
    assert_eq!(started.get(), 0);
}

/// A restore refused at plan time still starts the service it stopped
/// (B Task 10 I5).
#[test]
fn a_refused_restore_still_starts_the_service_again() {
    let fixture = fixture();
    stage_restore(&fixture.roots, &fixture.store, true).unwrap();
    // The staged data went away: the restore is GONE.
    std::fs::remove_dir_all(fixture.roots.core.join("backups/staging")).unwrap();
    let started = Cell::new(0);
    let (apply, start) = applier(&fixture, &started);
    let code = Applier::new(&fixture.roots, &apply, &start)
        .run(Duration::from_secs(10), Duration::from_millis(100));
    assert_eq!(code, EXIT_FAILED);
    assert_eq!(started.get(), 1);
    assert!(!restore_waits(&fixture.roots));
    // The flag is taken once, and the record names no restore.
    assert!(!take_service_restart(&fixture.roots));
    assert!(bruhs_core::backup::result(&fixture.roots).is_none());
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
}

#[test]
fn a_handed_over_desktop_lock_counts_as_the_callers() {
    let fixture = fixture();
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    let path = bruhs_core::backup::instance_lock_path(&fixture.roots.desktop);
    let app = bruhs_core::backup::take_instance_lock(&path)
        .unwrap()
        .unwrap();
    // Another handle on the same file doesn't hold the app's lock.
    assert!(handed_lock(File::open(&path).unwrap()).is_none());
    // The app's own handle, as `--once` gets it on standard input, does.
    let handed = handed_lock(app.try_clone().unwrap()).unwrap();
    assert_eq!(
        apply_pending(&fixture.roots, &fixture.store, None).unwrap(),
        ApplyOutcome::Busy(Holder::Desktop)
    );
    assert!(matches!(
        apply_pending(&fixture.roots, &fixture.store, Some(&handed)).unwrap(),
        ApplyOutcome::Applied(_)
    ));
    assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
    drop(handed);
    // The app still holds its lock.
    assert!(bruhs_core::backup::take_instance_lock(&path)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn exit_soon_stops_the_server_the_usual_way() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let host = bruhs_core::backup::BackupHost::new(
        Roots {
            home: dir.path().to_path_buf(),
            core: dir.path().join("core"),
            desktop: dir.path().join("desktop"),
            config: dir.path().join("core"),
        },
        SecretStore::in_memory(),
    );
    RealRestoreControl::new(dir.path().to_path_buf()).exit_soon(host.hold_jobs().unwrap());
    tokio::time::timeout(Duration::from_secs(5), exit_requested())
        .await
        .unwrap();
    // No backup job starts before the exit (final review C-M2).
    assert!(host.hold_jobs().is_err());
}
