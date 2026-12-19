use super::*;
use bruhs_core::backup::test_support::{note, stage_restore, RESTORED, TODAY};
use bruhs_core::backup::{apply_pending, ApplyOutcome, Holder};

struct Fixture {
    _dir: bruhs_os::temp::TempDir,
    roots: Roots,
    store: SecretStore,
}

fn fixture() -> Fixture {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let home = base.join("home");
    let roots = Roots {
        home: home.clone(),
        core: home.join("core"),
        desktop: home.join("desktop"),
        config: home.join("core"),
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

fn in_process<'a>(fixture: &'a Fixture) -> impl Fn(&File, Duration) -> Try + 'a {
    move |lock, wait| apply_here(&fixture.roots, &fixture.store, lock, wait, &|| {})
}

/// Final review C-M1: the in-process apply starts the service the
/// restore stopped, once, whether it applied or was refused.
#[test]
fn the_apply_here_starts_the_service_again() {
    for (restart, refused) in [(true, false), (true, true), (false, false)] {
        let fixture = fixture();
        stage_restore(&fixture.roots, &fixture.store, restart).unwrap();
        if refused {
            std::fs::remove_dir_all(fixture.roots.core.join("backups/staging")).unwrap();
        }
        let lock = hold_at(&instance_lock_path(&fixture.roots.desktop)).unwrap();
        let started = std::cell::Cell::new(0);
        let start = || started.set(started.get() + 1);
        let tried = apply_here(
            &fixture.roots,
            &fixture.store,
            &lock,
            Duration::from_secs(20),
            &start,
        );
        let expected = if refused { Try::Failed } else { Try::Done };
        assert_eq!(tried, expected, "restart {restart} refused {refused}");
        assert_eq!(started.get(), u32::from(restart), "restart {restart}");
        assert!(!take_service_restart(&fixture.roots), "taken once");
    }
}

#[test]
fn the_service_starts_only_where_it_is_installed() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    assert!(service_start(Some(home.clone()), None, 501).is_none());
    assert!(service_start(None, None, 501).is_none());
    let (definition, program, args) = if cfg!(target_os = "macos") {
        (
            home.join("Library/LaunchAgents/dev.bruhs.server.plist"),
            "launchctl",
            vec!["kickstart", "gui/501/dev.bruhs.server"],
        )
    } else {
        (
            home.join(".config/systemd/user/bruhs-server.service"),
            "systemctl",
            vec!["--user", "start", "bruhs-server.service"],
        )
    };
    std::fs::create_dir_all(definition.parent().unwrap()).unwrap();
    std::fs::write(&definition, b"").unwrap();
    let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    assert_eq!(
        service_start(Some(home.clone()), None, 501),
        Some((program, args))
    );
    if cfg!(target_os = "linux") {
        // XDG_CONFIG_HOME names where the unit is.
        let elsewhere = dir.path().join("elsewhere");
        assert!(service_start(Some(home), Some(elsewhere), 501).is_none());
    }
}

#[test]
fn the_instance_lock_is_held_for_the_apps_life() {
    let fixture = fixture();
    let path = instance_lock_path(&fixture.roots.desktop);
    let first = hold_at(&path).unwrap();
    assert!(hold_at(&path).is_none());
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    assert_eq!(
        apply_pending(&fixture.roots, &fixture.store, None).unwrap(),
        ApplyOutcome::Busy(Holder::Desktop)
    );
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
    drop(first);
    assert!(matches!(
        apply_pending(&fixture.roots, &fixture.store, None).unwrap(),
        ApplyOutcome::Applied(_)
    ));
    assert!(hold_at(&path).is_some());
}

#[test]
fn a_relaunch_applies_once_the_quitting_app_lets_go() {
    let fixture = fixture();
    let path = instance_lock_path(&fixture.roots.desktop);
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    // The app that asked for the restore is still quitting.
    let quitting = hold_at(&path).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        drop(quitting);
    });
    let apply = in_process(&fixture);
    let start = start_at(
        &path,
        Some(&fixture.roots),
        &apply,
        Duration::from_secs(20),
        Duration::from_millis(100),
    );
    release.join().unwrap();
    let Start::Run(Some(lock)) = start else {
        panic!("the relaunch started without its lock");
    };
    assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
    // The lock stays held while the app runs.
    assert!(hold_at(&path).is_none());
    drop(lock);
    assert!(hold_at(&path).is_some());
}

#[test]
fn a_start_waits_for_a_restore_then_goes_on_or_stops() {
    let fixture = fixture();
    let path = instance_lock_path(&fixture.roots.desktop);
    let apply = in_process(&fixture);
    let start = |limit| {
        start_at(
            &path,
            Some(&fixture.roots),
            &apply,
            limit,
            Duration::from_millis(100),
        )
    };
    // Nothing waits: the lock, at once; and a second app beside it runs
    // without one (D17).
    let first = start(Duration::from_secs(5));
    assert!(matches!(first, Start::Run(Some(_))));
    assert!(matches!(start(Duration::from_secs(5)), Start::Run(None)));
    drop(first);
    // A server still holds its database: the app starts without
    // applying, and the restore waits (ruling F20 b).
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    let server = std::fs::create_dir_all(fixture.roots.core.join("server"))
        .and_then(|()| File::create(fixture.roots.core.join("server/reactive.sqlite3.lock")))
        .unwrap();
    server.lock().unwrap();
    assert!(matches!(
        start(Duration::from_millis(500)),
        Start::Run(Some(_))
    ));
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
    drop(server);
    // Another app holds the lock while the restore waits: this one
    // stops once the wait is over, rather than run where a later apply
    // could replace its data (B Task 10 I2).
    let other = hold_at(&path).unwrap();
    assert!(matches!(start(Duration::from_millis(500)), Start::Exit));
    assert_eq!(note(&fixture.roots).as_deref(), Some(TODAY));
    drop(other);
    assert!(matches!(
        start(Duration::from_secs(20)),
        Start::Run(Some(_))
    ));
    assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
}

/// No try at the restore outlives a start that gives up on it (B Task
/// 10 I1).
#[test]
fn no_try_outlives_the_start() {
    let fixture = fixture();
    let path = instance_lock_path(&fixture.roots.desktop);
    stage_restore(&fixture.roots, &fixture.store, false).unwrap();
    // A try that still runs stops the start.
    let still_running = |_: &File, _: Duration| Try::Running;
    assert!(matches!(
        start_at(
            &path,
            Some(&fixture.roots),
            &still_running,
            Duration::from_secs(5),
            Duration::from_millis(100),
        ),
        Start::Exit
    ));
    // In this process a try can't be stopped: out of time, it answers
    // Running, and it goes on to finish.
    let lock = hold_at(&path).unwrap();
    assert_eq!(
        apply_here(
            &fixture.roots,
            &fixture.store,
            &lock,
            Duration::ZERO,
            &|| {}
        ),
        Try::Running
    );
    let begun = Instant::now();
    while restore_waits(&fixture.roots) && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(note(&fixture.roots).as_deref(), Some(RESTORED));
    // A bundled server's try is stopped and waited for.
    let dir = bruhs_os::temp::tempdir().unwrap();
    let server = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        path
    };
    let pid_file = dir.path().join("pid");
    let stuck = server(
        "stuck.sh",
        &format!("echo $$ > '{}'\nexec sleep 30", pid_file.display()),
    );
    let begun = Instant::now();
    assert_eq!(
        apply_bundled(&fixture.roots, &stuck, &lock, Duration::from_secs(3)),
        Try::Waiting
    );
    assert!(begun.elapsed() < Duration::from_secs(15));
    // Reaped either way; when it got as far as `sleep`, that is gone.
    if let Ok(pid) = std::fs::read_to_string(&pid_file) {
        let alive = std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "the stuck try still runs");
    }
    // Once its apply has begun (a journal), the try is left to finish
    // under the lock and the start doesn't go on (B Task 10 N2).
    let backups = fixture.roots.core.join("backups");
    let journal_pid = dir.path().join("journal-pid");
    let applying_server = server(
        "applying.sh",
        &format!("echo $$ > '{}'\nexec sleep 30", journal_pid.display()),
    );
    std::fs::create_dir_all(&backups).unwrap();
    std::fs::write(backups.join("apply.json"), "").unwrap();
    assert_eq!(
        apply_bundled(
            &fixture.roots,
            &applying_server,
            &lock,
            Duration::from_secs(3)
        ),
        Try::Running
    );
    let begun = Instant::now();
    while !std::fs::read_to_string(&journal_pid).is_ok_and(|pid| pid.ends_with('\n'))
        && begun.elapsed() < Duration::from_secs(30)
    {
        std::thread::sleep(Duration::from_millis(50));
    }
    let pid = std::fs::read_to_string(&journal_pid).unwrap();
    let signal = |signal: &str| {
        std::process::Command::new("kill")
            .args([signal, pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(signal("-0"), "the applying try was stopped");
    assert!(signal("-KILL"));
    std::fs::remove_file(backups.join("apply.json")).unwrap();
    // Its answers map as `--once` gives them.
    for (code, answer) in [(0, Try::Done), (1, Try::Failed), (75, Try::Waiting)] {
        let quick = server(&format!("exit-{code}.sh"), &format!("exit {code}"));
        assert_eq!(
            apply_bundled(&fixture.roots, &quick, &lock, Duration::from_secs(10)),
            answer
        );
    }
}
