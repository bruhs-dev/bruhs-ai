//! The desktop app's instance lock (D17, ruling F21) and the restore its
//! start applies (D16, rulings F20 and F23).
//!
//! The app holds `desktop.instance.lock` at the top of the desktop root for
//! its whole life, so a restore never replaces data under it. A relaunch
//! that a restore asked for waits up to a minute for the quitting app to
//! let go, then applies the waiting restore with the lock in hand: a
//! packaged app through its own `bruhs-server restore-apply --once` (whose
//! keychain items the server and the background service can then read
//! without asking), a source build in this process, which then starts the
//! background service again when the restore stopped it. Only outcomes
//! are logged, never a path or a name from inside a backup.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bruhs_core::backup::{
    applying, instance_lock_path, restore_waits, take_instance_lock, take_service_restart, Roots,
};
use bruhs_core::secrets::{SecretChoice, SecretStore};

/// How long a start waits for the quitting app and for the restore.
const START_LIMIT: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(1);
/// The least time a try gets, even at the deadline: a try that only meets
/// a held lock answers in well under a second, so only one held up (by a
/// keychain prompt) runs past it.
const TRY_FLOOR: Duration = Duration::from_secs(5);
/// How often the wait for the quitting app logs it.
const WAITING_LOG_EVERY: Duration = Duration::from_secs(10);
/// What a packaged app's server answers from `restore-apply --once`.
const EXIT_DONE: i32 = 0;
const EXIT_FAILED: i32 = 1;
/// How a start ends when a restore is half applied and nothing opens.
const EXIT_WAITING: i32 = 75;
/// The background service's launchd label and systemd unit, as
/// `bruhs-server service install` names them (`service.rs`).
const SERVICE_LABEL: &str = "dev.bruhs.server";
const SERVICE_UNIT: &str = "bruhs-server.service";

/// What one try at the waiting restore came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Try {
    /// Nothing waits any more.
    Done,
    /// Refused for good; nothing waits any more.
    Failed,
    /// A lock is held, an error left it waiting, or time ran out and the
    /// try was stopped.
    Waiting,
    /// Time ran out and the try still runs: it can't be stopped, so the
    /// app must not start (B Task 10 I1).
    Running,
}

/// How the app's start goes on.
enum Start {
    /// Run, keeping this lock (when it got one) for the app's life.
    Run(Option<File>),
    /// Stop without opening anything: a restore is half applied or still
    /// being applied, or it waits while another app holds the lock.
    Exit,
}

/// The instance lock at `path`, without waiting. `None` when another app
/// holds it, or (logged) when it can't be taken.
fn hold_at(path: &Path) -> Option<File> {
    if let Some(folder) = path.parent() {
        if let Err(error) = std::fs::create_dir_all(folder) {
            tracing::warn!("couldn't make the app's data folder: {error}");
            return None;
        }
    }
    match take_instance_lock(path) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!("couldn't take the instance lock: {error}");
            None
        }
    }
}

/// Takes the instance lock and applies a waiting restore with it (ruling
/// F21 a), before anything opens the app's data. Keep the answer for the
/// app's life. The app stops here, opening nothing (ruling F20), when a
/// restore is half applied, when a try at it still runs at the deadline,
/// or when one waits while another app holds the lock. With nothing
/// waiting, a second app runs without the lock (D17).
pub fn apply_restore_at_start() -> Option<File> {
    let root = crate::paths::app_data_dir()?;
    let roots = Roots::from_env();
    let bundled_server = bruhs_core::updates::release::current_app_bundle()
        .map(|bundle| bundle.join("Contents/MacOS/bruhs-server"))
        .filter(|server| server.is_file());
    // One store for every try (B Task 10 N1); only a source build uses it.
    let store = bundled_server
        .is_none()
        .then(|| SecretChoice::from_env().store());
    let apply = |lock: &File, wait: Duration| match (&roots, &bundled_server, &store) {
        (Some(roots), Some(server), _) => apply_bundled(roots, server, lock, wait),
        (Some(roots), None, Some(store)) => apply_here(roots, store, lock, wait, &start_service),
        _ => Try::Done,
    };
    match start_at(
        &instance_lock_path(&root),
        roots.as_ref(),
        &apply,
        START_LIMIT,
        PAUSE,
    ) {
        Start::Run(lock) => lock,
        Start::Exit => std::process::exit(EXIT_WAITING),
    }
}

fn start_at(
    path: &Path,
    roots: Option<&Roots>,
    apply: &dyn Fn(&File, Duration) -> Try,
    limit: Duration,
    pause: Duration,
) -> Start {
    let waits = || roots.is_some_and(restore_waits);
    let deadline = Instant::now() + limit;
    let mut logged: Option<Instant> = None;
    // A relaunch waits for the app that asked for the restore to quit.
    let lock = loop {
        if let Some(lock) = hold_at(path) {
            break Some(lock);
        }
        if logged.is_none_or(|last| last.elapsed() >= WAITING_LOG_EVERY) {
            logged = Some(Instant::now());
            tracing::info!("another Bruhs app holds the instance lock");
        }
        if waits() && Instant::now() < deadline {
            std::thread::sleep(pause);
        } else {
            break None;
        }
    };
    let Some(roots) = roots else {
        return Start::Run(lock);
    };
    let Some(lock) = lock else {
        if restore_waits(roots) {
            tracing::error!(
                "a restore waits and another Bruhs app holds the instance lock; Bruhs stops"
            );
            return Start::Exit;
        }
        return Start::Run(None);
    };
    if !restore_waits(roots) {
        return Start::Run(Some(lock));
    }
    tracing::info!("applying the waiting restore");
    let deadline = Instant::now() + limit;
    loop {
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .max(TRY_FLOOR);
        match apply(&lock, wait) {
            Try::Done | Try::Failed => return Start::Run(Some(lock)),
            Try::Running => {
                tracing::error!("a restore is still being applied; Bruhs starts once it finishes");
                return Start::Exit;
            }
            Try::Waiting if Instant::now() >= deadline => {
                return stop_if_half_applied(roots, lock);
            }
            Try::Waiting => std::thread::sleep(pause),
        }
    }
}

/// The app starts without applying, unless an apply is half done.
fn stop_if_half_applied(roots: &Roots, lock: File) -> Start {
    if applying(roots) {
        tracing::error!("a restore is half applied; Bruhs starts once it finishes");
        Start::Exit
    } else {
        tracing::warn!("a restore waits; Bruhs starts without it");
        Start::Run(Some(lock))
    }
}

/// Applies the waiting restore in this process, waiting at most `wait`
/// for the keychain. A try still running then can't be stopped, so it
/// answers [`Try::Running`] and the app doesn't start. Once nothing waits,
/// `start_service` runs when the restore stopped the background service
/// (final review C-M1), as the server's applier does.
fn apply_here(
    roots: &Roots,
    store: &SecretStore,
    lock: &File,
    wait: Duration,
    start_service: &dyn Fn(),
) -> Try {
    let tried = try_here(roots, store, lock, wait);
    // A rollback keeps the flag too (B Task 8 N1).
    if matches!(tried, Try::Done | Try::Failed) && take_service_restart(roots) {
        start_service();
    }
    tried
}

/// One try of [`apply_here`].
fn try_here(roots: &Roots, store: &SecretStore, lock: &File, wait: Duration) -> Try {
    let lock = match lock.try_clone() {
        Ok(lock) => lock,
        Err(error) => {
            tracing::warn!("couldn't share the instance lock: {error}");
            return Try::Waiting;
        }
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let (roots, store) = (roots.clone(), store.clone());
    let spawned = std::thread::Builder::new()
        .name("restore-at-start".into())
        .spawn(move || {
            let outcome = bruhs_core::backup::apply_pending(&roots, &store, Some(&lock));
            let waits = outcome.is_err() && restore_waits(&roots);
            // The receiver may be gone after a timeout.
            let _ = sender.send((outcome, waits));
        });
    if let Err(error) = spawned {
        tracing::warn!("no thread for the restore: {error}");
        return Try::Waiting;
    }
    use bruhs_core::backup::ApplyOutcome;
    match receiver.recv_timeout(wait) {
        Ok((Ok(ApplyOutcome::NothingPending), _)) => Try::Done,
        Ok((Ok(ApplyOutcome::Applied(result)), _)) => {
            tracing::info!(warnings = result.warnings.len(), "the restore is in place");
            Try::Done
        }
        Ok((Ok(ApplyOutcome::Busy(_)), _)) => Try::Waiting,
        Ok((Err(error), waits)) => {
            tracing::warn!("restore not applied: {}", error.message());
            if waits {
                Try::Waiting
            } else {
                Try::Failed
            }
        }
        Err(_) => Try::Running,
    }
}

/// Starts the background service again, logging the outcome. Only one
/// installed under this `HOME` is asked, and it stays loaded, as
/// `bruhs-server`'s own restart after a restore does.
fn start_service() {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    // SAFETY: getuid has no preconditions and can't fail.
    let uid = unsafe { libc::getuid() };
    let Some((program, args)) = service_start(home, config, uid) else {
        return;
    };
    let status = std::process::Command::new(program)
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match status {
        Ok(status) if status.success() => tracing::info!("the background service starts again"),
        _ => tracing::warn!("the background service didn't start again"),
    }
}

/// The command that starts the installed background service: `launchctl
/// kickstart` on macOS, `systemctl --user start` on Linux. `None` when
/// its definition isn't under `home` (or `config` on Linux).
fn service_start(
    home: Option<PathBuf>,
    config: Option<PathBuf>,
    uid: u32,
) -> Option<(&'static str, Vec<OsString>)> {
    if cfg!(target_os = "macos") {
        let plist = home?
            .join("Library/LaunchAgents")
            .join(format!("{SERVICE_LABEL}.plist"));
        plist.is_file().then(|| {
            (
                "launchctl",
                vec![
                    "kickstart".into(),
                    format!("gui/{uid}/{SERVICE_LABEL}").into(),
                ],
            )
        })
    } else if cfg!(target_os = "linux") {
        let config = config.or_else(|| Some(home?.join(".config")))?;
        let unit = config.join("systemd/user").join(SERVICE_UNIT);
        unit.is_file().then(|| {
            (
                "systemctl",
                vec!["--user".into(), "start".into(), SERVICE_UNIT.into()],
            )
        })
    } else {
        None
    }
}

/// Applies the waiting restore through the bundle's `bruhs-server
/// restore-apply --once` (ruling F23), handing it the instance lock as
/// standard input. Waits at most `wait`. A server still trying then is
/// stopped and waited for while nothing has moved yet (no journal), so no
/// try outlives the start (B Task 10 I1); once its apply has begun it is
/// left to finish under the lock, and the answer is [`Try::Running`]
/// (N2).
fn apply_bundled(roots: &Roots, server: &Path, lock: &File, wait: Duration) -> Try {
    let stdin = match lock.try_clone() {
        Ok(lock) => lock,
        Err(error) => {
            tracing::warn!("couldn't share the instance lock: {error}");
            return Try::Waiting;
        }
    };
    let log = bruhs_core::backup::open_restore_log(&roots.core).ok();
    let output = |log: &Option<File>| {
        log.as_ref()
            .and_then(|log| log.try_clone().ok())
            .map_or_else(std::process::Stdio::null, std::process::Stdio::from)
    };
    let child = std::process::Command::new(server)
        .args(["restore-apply", "--once"])
        .env_remove("BRUHS_EXIT_WITH_PARENT")
        .stdin(stdin)
        .stdout(output(&log))
        .stderr(output(&log))
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!("couldn't start the server to apply the restore: {error}");
            return Try::Waiting;
        }
    };
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match status.code() {
                    Some(EXIT_DONE) => Try::Done,
                    Some(EXIT_FAILED) => Try::Failed,
                    _ => Try::Waiting,
                }
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) if applying(roots) => {
                tracing::warn!("the restore is being applied; it finishes on its own");
                return Try::Running;
            }
            Ok(None) => {
                tracing::warn!("the restore took too long; stopping its try");
                if let Err(error) = child.kill() {
                    tracing::warn!("couldn't stop the restore's try: {error}");
                }
                return match child.wait() {
                    Ok(_) => Try::Waiting,
                    Err(_) => Try::Running,
                };
            }
            Err(error) => {
                tracing::warn!("lost the server applying the restore: {error}");
                let _ = child.kill();
                return match child.wait() {
                    Ok(_) => Try::Waiting,
                    Err(_) => Try::Running,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests;
