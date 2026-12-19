//! Run bruhs-server as a login service (launchd on macOS, a systemd user unit
//! on Linux) so reactive agents keep working after the app quits.
//!
//! The service starts this same binary with the `BRUHS_*` settings and `PATH`
//! of the process that installed it (agents need `PATH` to find their CLIs).
//! It restarts only after a failure: while the app's own server holds the
//! port and the automation database, the service's start fails and is retried
//! every 30 seconds, so it takes over once the app quits.
//!
//! The service never runs the installing binary in place. Install copies the
//! binary into a verified release under the app data
//! directory (`service/releases/<id>`) and the definition points there, so a
//! build that lives in a folder a background job may not read, or that later
//! moves or is rebuilt, does not decide whether the service starts. Releases
//! are owned by a manifest; upgrade keeps the previous release for rollback and
//! uninstall removes only owned releases, never logs or other app data.

use bruhs_models::api::{BackgroundService, BackgroundServiceAction};
#[cfg(unix)]
pub(crate) use restore::{start_after_restore, stop_for_restore};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(unix)]
mod restore;

const LABEL: &str = "dev.bruhs.server";
const UNIT: &str = "bruhs-server.service";
/// Settings that describe this process's own lifetime, not the service's,
/// the acceptance script's in-memory secrets (a service installed from such
/// a server would start with an empty vault and keep nothing), and a debug
/// build's test app upstream (D24).
const SKIPPED_ENV: [&str; 3] = [
    "BRUHS_EXIT_WITH_PARENT",
    "BRUHS_SECRET_STORE",
    bruhs_core::apps::APPS_UPSTREAM_ENV,
];

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Failed(String),
}

fn home() -> Result<PathBuf, ServiceError> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| ServiceError::Failed("HOME is not set.".into()))
}

fn definition_path() -> Result<PathBuf, ServiceError> {
    if cfg!(target_os = "macos") {
        Ok(home()?
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist")))
    } else if cfg!(target_os = "linux") {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .map_or_else(|| home().map(|home| home.join(".config")), Ok)?;
        Ok(config.join("systemd/user").join(UNIT))
    } else {
        Err(ServiceError::Unsupported(
            "Background service install supports macOS and Linux.".into(),
        ))
    }
}

/// Whether the installer copies variable `key` into the service.
fn carried(key: &str) -> bool {
    (key.starts_with("BRUHS_") && !SKIPPED_ENV.contains(&key)) || key == "PATH"
}

/// Environment carried into the service, sorted for a stable definition.
fn environment() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars().filter(|(key, _)| carried(key)).collect();
    env.sort();
    env
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn launchd_plist(binary: &Path, env: &[(String, String)], log_dir: &Path) -> String {
    let variables = env
        .iter()
        .map(|(key, value)| {
            format!(
                "\t\t<key>{}</key>\n\t\t<string>{}</string>\n",
                xml(key),
                xml(value)
            )
        })
        .collect::<String>();
    let log = |name: &str| xml(&log_dir.join(name).display().to_string());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>Label</key>\n\t<string>{LABEL}</string>\n\t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{}</string>\n\t</array>\n\t<key>EnvironmentVariables</key>\n\t<dict>\n{variables}\t</dict>\n\t<key>RunAtLoad</key>\n\t<true/>\n\t<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>\n\t<key>ThrottleInterval</key>\n\t<integer>30</integer>\n\t<key>ProcessType</key>\n\t<string>Background</string>\n\t<key>StandardOutPath</key>\n\t<string>{}</string>\n\t<key>StandardErrorPath</key>\n\t<string>{}</string>\n</dict>\n</plist>\n",
        xml(&binary.display().to_string()),
        log("bruhs-server.service.log"),
        log("bruhs-server.service.log"),
    )
}

fn systemd_quote(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    )
}

pub(crate) fn systemd_unit(binary: &Path, env: &[(String, String)]) -> String {
    let variables = env
        .iter()
        .map(|(key, value)| format!("Environment={}\n", systemd_quote(&format!("{key}={value}"))))
        .collect::<String>();
    format!(
        "[Unit]\nDescription=bruhs local server and automations\nAfter=network-online.target\n\n[Service]\nExecStart={}\n{variables}Restart=on-failure\nRestartSec=30\n\n[Install]\nWantedBy=default.target\n",
        systemd_quote(&binary.display().to_string())
    )
}

fn run(program: &str, args: &[&str]) -> Result<String, ServiceError> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| ServiceError::Failed(format!("Could not run {program}: {error}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(ServiceError::Failed(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

fn gui_domain() -> Result<String, ServiceError> {
    Ok(format!("gui/{}", run("id", &["-u"])?))
}

fn log_dir() -> Result<PathBuf, ServiceError> {
    bruhs_os::ProjectDirs::from("dev", "bruhs", "bruhs-ai")
        .map(|dirs| dirs.data_local_dir().join("logs"))
        .ok_or_else(|| ServiceError::Failed("Could not find the app data directory.".into()))
}

// ── Service releases ───────────────────────────────────────────────────────

/// Marks a release directory as written by `service install`.
const RELEASE_MANIFEST: &str = "bruhs-service-release.json";
/// Marks an in-progress or abandoned staging directory as ours.
const STAGING_MARKER: &str = "bruhs-service-staging.json";
const RELEASE_BINARY: &str = "bruhs-server";
/// Written into every marker; a directory without it is never ours.
const OWNER: &str = "bruhs-server service install";
/// How long install/uninstall waits for another one to finish.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Where the service's own copies live, outside any user folder.
fn service_home() -> Result<PathBuf, ServiceError> {
    bruhs_os::ProjectDirs::from("dev", "bruhs", "bruhs-ai")
        .map(|dirs| dirs.data_local_dir().join("service"))
        .ok_or_else(|| ServiceError::Failed("Could not find the app data directory.".into()))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ReleaseManifest {
    owner: String,
    binary_sha256: String,
    /// Where the binary was copied from, for the record only.
    installed_from: String,
    /// The crew protocol this release speaks; 0 for a release older than the field.
    #[serde(default)]
    reactive_protocol: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct StagingMarker {
    owner: String,
    pid: u32,
    started_ns: u128,
}

/// A complete, verified release the definition can point at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    pub dir: PathBuf,
    pub binary: PathBuf,
}

fn io_failed(what: &str, path: &Path, error: impl std::fmt::Display) -> ServiceError {
    ServiceError::Failed(format!("Could not {what} {}: {error}", path.display()))
}

/// The entry itself, never what a symbolic link points at.
fn entry_kind(path: &Path) -> Option<std::fs::FileType> {
    std::fs::symlink_metadata(path)
        .ok()
        .map(|meta| meta.file_type())
}
fn is_real_dir(path: &Path) -> bool {
    entry_kind(path).is_some_and(|kind| kind.is_dir())
}
fn is_real_file(path: &Path) -> bool {
    entry_kind(path).is_some_and(|kind| kind.is_file())
}
#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 == 0o111)
}
#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    is_real_file(path)
}

/// Flush a directory's entries (new names, renames) to disk.
fn sync_dir(dir: &Path) -> Result<(), ServiceError> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)
            .and_then(|handle| handle.sync_all())
            .map_err(|e| io_failed("flush", dir, e))
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

fn sha256_file(path: &Path) -> Result<String, ServiceError> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| io_failed("read", path, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| io_failed("read", path, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Content address of a release: its binary.
fn release_id(binary_sha256: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(binary_sha256.as_bytes());
    hasher.finalize()[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Our manifest, read only from a real directory and a real file.
fn read_manifest(dir: &Path) -> Option<ReleaseManifest> {
    let file = dir.join(RELEASE_MANIFEST);
    if !is_real_dir(dir) || !is_real_file(&file) {
        return None;
    }
    let manifest: ReleaseManifest = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (manifest.owner == OWNER).then_some(manifest)
}

fn read_staging_marker(dir: &Path) -> Option<StagingMarker> {
    let file = dir.join(STAGING_MARKER);
    if !is_real_dir(dir) || !is_real_file(&file) {
        return None;
    }
    let marker: StagingMarker = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (marker.owner == OWNER).then_some(marker)
}

/// A release is usable only if its boundary is made of real entries (no
/// symbolic links at the directory, binary or manifest), the binary
/// is executable, and every byte matches the manifest.
fn verify_release(dir: &Path, expected: &ReleaseManifest) -> bool {
    let binary = dir.join(RELEASE_BINARY);
    is_real_dir(dir)
        && is_real_file(&binary)
        && is_executable(&binary)
        && read_manifest(dir).as_ref() == Some(expected)
        && sha256_file(&binary).ok().as_deref() == Some(expected.binary_sha256.as_str())
}

/// A real copy (never a link), flushed to disk.
fn copy_synced(from: &Path, to: &Path) -> Result<(), ServiceError> {
    std::fs::copy(from, to).map_err(|e| io_failed("copy", from, e))?;
    std::fs::File::open(to)
        .and_then(|file| file.sync_all())
        .map_err(|e| io_failed("flush", to, e))
}

/// Write a file durably: flushed before it is visible under its name.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    use std::io::Write;
    let mut file = std::fs::File::create(path).map_err(|e| io_failed("write", path, e))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| io_failed("write", path, e))
}

fn now_ns() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}

/// Whether a process with this id still exists (signal 0 delivers nothing).
fn process_alive(pid: u32) -> bool {
    pid == std::process::id()
        || Command::new("kill")
            .args(["-0", &pid.to_string()])
            .output()
            .is_ok_and(|output| output.status.success())
}

/// Serialises install, uninstall and pruning for one service home: held from
/// before the first change until the last one, released on drop.
pub(crate) struct HomeLock {
    _file: std::fs::File,
}

pub(crate) fn lock_home(home: &Path, wait: std::time::Duration) -> Result<HomeLock, ServiceError> {
    std::fs::create_dir_all(home).map_err(|e| io_failed("create", home, e))?;
    let path = home.join(".lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| io_failed("open", &path, e))?;
    let deadline = std::time::Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(HomeLock { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(ServiceError::Failed(
                    "Another service install or uninstall is running. Try again when it finishes."
                        .into(),
                ))
            }
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(io_failed("lock", &path, error))
            }
        }
    }
}

/// Copy `binary` into a verified release under `home`, reusing
/// an identical owned release. Must be called with the home lock held.
///
/// Work happens in a marked staging directory that is renamed into place only
/// after every byte is verified and flushed. A directory at the release's name
/// that is not ours (no owned manifest, or not a real directory) is left
/// byte-for-byte untouched and the install stops.
pub(crate) fn stage_release(
    _lock: &HomeLock,
    home: &Path,
    binary: &Path,
) -> Result<Release, ServiceError> {
    if !is_real_file(binary) {
        return Err(ServiceError::Failed(format!(
            "The server binary at {} is not a plain file.",
            binary.display()
        )));
    }
    let manifest = ReleaseManifest {
        owner: OWNER.into(),
        binary_sha256: sha256_file(binary)?,
        installed_from: binary.display().to_string(),
        reactive_protocol: bruhs_models::crew::CREW_PROTOCOL,
    };
    let releases = home.join("releases");
    std::fs::create_dir_all(&releases).map_err(|e| io_failed("create", &releases, e))?;
    if !is_real_dir(&releases) {
        return Err(ServiceError::Failed(format!(
            "{} is not a plain directory; nothing was installed.",
            releases.display()
        )));
    }
    let id = release_id(&manifest.binary_sha256);
    let dir = releases.join(&id);
    let release = Release {
        binary: dir.join(RELEASE_BINARY),
        dir: dir.clone(),
    };
    let existing = entry_kind(&dir).is_some();
    let owned = read_manifest(&dir);
    if let Some(found) = &owned {
        let same = found.binary_sha256 == manifest.binary_sha256;
        if same && verify_release(&dir, found) {
            return Ok(release);
        }
    } else if existing {
        return Err(ServiceError::Failed(format!(
            "{} exists but was not created by service install; it was left untouched and nothing was installed.",
            dir.display()
        )));
    }
    let nonce = now_ns();
    let staging = releases.join(format!(".staging-{}-{nonce}", std::process::id()));
    let staged = (|| {
        std::fs::create_dir(&staging).map_err(|e| io_failed("create", &staging, e))?;
        let marker = StagingMarker {
            owner: OWNER.into(),
            pid: std::process::id(),
            started_ns: nonce,
        };
        write_synced(
            &staging.join(STAGING_MARKER),
            &serde_json::to_vec(&marker).map_err(|e| ServiceError::Failed(e.to_string()))?,
        )?;
        copy_synced(binary, &staging.join(RELEASE_BINARY))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                staging.join(RELEASE_BINARY),
                std::fs::Permissions::from_mode(0o755),
            )
            .map_err(|e| io_failed("mark executable", &staging, e))?;
        }
        write_synced(
            &staging.join(RELEASE_MANIFEST),
            &serde_json::to_vec_pretty(&manifest)
                .map_err(|e| ServiceError::Failed(e.to_string()))?,
        )?;
        // The marker goes once the release is complete; the manifest now owns it.
        std::fs::remove_file(staging.join(STAGING_MARKER))
            .map_err(|e| io_failed("finish", &staging, e))?;
        sync_dir(&staging)?;
        if !verify_release(&staging, &manifest) {
            return Err(ServiceError::Failed(
                "The copied service files did not match their source; nothing was installed."
                    .into(),
            ));
        }
        // Our own unusable release with this id is moved aside, then removed.
        if owned.is_some() {
            let aside = releases.join(format!(".stale-{id}-{nonce}"));
            std::fs::rename(&dir, &aside).map_err(|e| io_failed("replace", &dir, e))?;
            let _ = std::fs::remove_dir_all(&aside);
        }
        std::fs::rename(&staging, &dir).map_err(|e| io_failed("publish", &dir, e))?;
        sync_dir(&releases)
    })();
    if let Err(error) = staged {
        if read_staging_marker(&staging).is_some() || read_manifest(&staging).is_some() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        return Err(error);
    }
    Ok(release)
}

/// Remove owned releases except `keep`. Owned means a real directory directly
/// under `home/releases` that carries our release manifest, or our staging
/// marker from a process that no longer exists. Names alone never count, and
/// nothing else, inside or outside `home/releases`, is touched. Must be called
/// with the home lock held.
pub(crate) fn prune_releases(_lock: &HomeLock, home: &Path, keep: &[&Path]) -> Vec<PathBuf> {
    let releases = home.join("releases");
    if !is_real_dir(&releases) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&releases) else {
        return Vec::new();
    };
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if keep.contains(&path.as_path()) || !is_real_dir(&path) {
            continue;
        }
        let owned = read_manifest(&path).is_some()
            || read_staging_marker(&path).is_some_and(|marker| !process_alive(marker.pid));
        if owned && std::fs::remove_dir_all(&path).is_ok() {
            removed.push(path);
        }
    }
    let _ = sync_dir(&releases);
    removed
}

/// The release directory a definition's binary belongs to, if it is one of ours.
fn release_of(home: &Path, binary: &Path) -> Option<PathBuf> {
    let dir = binary.parent()?;
    (dir.parent()? == home.join("releases") && read_manifest(dir).is_some())
        .then(|| dir.to_path_buf())
}

// ── Definition switch ──────────────────────────────────────────────────────

/// How an unload ended. Absence is a confirmed outcome, not a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unloaded {
    /// The service was loaded and is now confirmed not running.
    Stopped,
    /// The service manager confirms there was nothing loaded.
    WasAbsent,
}

/// What a service manager query established about the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JobState {
    /// The manager positively reports no such job.
    NotLoaded,
    /// The job is known but not running (systemd: loaded, inactive, no PID).
    Inactive,
    /// The job is loaded or running.
    Running,
    /// The query failed or answered in a way that settles nothing.
    Indeterminate(String),
}

/// One finished external command, or why it could not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueryOutput {
    /// `None` when the process ended without an exit code (a signal).
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a manager command; a fake in tests.
pub(crate) type Runner = dyn Fn(&str, &[&str]) -> Result<QueryOutput, String>;

fn real_runner(program: &str, args: &[&str]) -> Result<QueryOutput, String> {
    Command::new(program)
        .args(args)
        .output()
        .map(|output| QueryOutput {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
        .map_err(|error| format!("{program} could not run: {error}"))
}

fn summary(output: &QueryOutput) -> String {
    let text = format!("{} {}", output.stdout.trim(), output.stderr.trim());
    let text = text.trim();
    match output.code {
        Some(code) => format!("exit {code}: {text}"),
        None => format!("ended by a signal: {text}"),
    }
}

/// `launchctl print <domain>/<label>`: exit 0 means the job is in the domain.
/// Only launchd's own "no such service" answer (exit 113 naming this label)
/// means absent; a missing domain (112), a permission error or anything else
/// is indeterminate.
pub(crate) fn parse_launchctl_print(output: &QueryOutput, label: &str) -> JobState {
    let text = format!("{}\n{}", output.stdout, output.stderr);
    match output.code {
        Some(0) => JobState::Running,
        Some(113) if text.contains(&format!("Could not find service \"{label}\"")) => {
            JobState::NotLoaded
        }
        _ => JobState::Indeterminate(summary(output)),
    }
}

/// `systemctl --user show <unit> --property=LoadState,ActiveState,MainPID`.
/// systemd answers this with exit 0 even for unknown units, so a nonzero exit
/// (no user bus, permission) is indeterminate, as is any missing field.
pub(crate) fn parse_systemctl_show(output: &QueryOutput) -> JobState {
    if output.code != Some(0) {
        return JobState::Indeterminate(summary(output));
    }
    let field = |name: &str| {
        output
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(str::trim)
    };
    let (Some(load), Some(active), Some(pid)) =
        (field("LoadState"), field("ActiveState"), field("MainPID"))
    else {
        return JobState::Indeterminate(summary(output));
    };
    let Ok(pid) = pid.parse::<u32>() else {
        return JobState::Indeterminate(summary(output));
    };
    match (load, active, pid) {
        (_, "active" | "activating" | "deactivating" | "reloading" | "refreshing", _) => {
            JobState::Running
        }
        (_, _, pid) if pid != 0 => JobState::Running,
        ("not-found", "inactive", 0) => JobState::NotLoaded,
        ("loaded" | "masked", "inactive" | "failed", 0) => JobState::Inactive,
        _ => JobState::Indeterminate(summary(output)),
    }
}

/// Turn an unload attempt and the follow-up state into a confirmed outcome.
fn confirm_unloaded(
    unload_succeeded: bool,
    state: JobState,
    detail: &str,
) -> Result<Unloaded, ServiceError> {
    match state {
        JobState::NotLoaded if unload_succeeded => Ok(Unloaded::Stopped),
        JobState::NotLoaded => Ok(Unloaded::WasAbsent),
        JobState::Inactive => Ok(Unloaded::Stopped),
        JobState::Running => Err(ServiceError::Failed(format!(
            "The service is still loaded after the attempt to stop it.{detail}"
        ))),
        JobState::Indeterminate(why) => Err(ServiceError::Failed(format!(
            "Could not confirm that the service stopped ({why}).{detail}"
        ))),
    }
}

/// Time for the stop-confirmation wait; the real clock in use, a fake in tests
/// so a persistent or unknown state does not cost the full deadline.
trait Clock {
    fn now(&self) -> std::time::Instant;
    fn sleep(&self, pause: std::time::Duration);
}

struct RealClock;
impl Clock for RealClock {
    fn now(&self) -> std::time::Instant {
        std::time::Instant::now()
    }
    fn sleep(&self, pause: std::time::Duration) {
        std::thread::sleep(pause);
    }
}
static REAL_CLOCK: RealClock = RealClock;

/// How long a job may still be listed after a stop command that succeeded.
#[derive(Debug, Clone, Copy)]
struct Settle {
    deadline: std::time::Duration,
    interval: std::time::Duration,
}
const SETTLE: Settle = Settle {
    deadline: std::time::Duration::from_secs(10),
    interval: std::time::Duration::from_millis(200),
};

/// After a stop command succeeded, a manager may keep listing the job while it
/// tears it down. Re-query a `Running` answer until the deadline; any other
/// answer is final at once, so an unknown state never waits and never becomes
/// absence. `Running` at the deadline stays `Running`.
fn settle_state(query: &dyn Fn() -> JobState, clock: &dyn Clock, settle: Settle) -> JobState {
    let started = clock.now();
    loop {
        let state = query();
        if state != JobState::Running
            || clock.now().saturating_duration_since(started) >= settle.deadline
        {
            return state;
        }
        clock.sleep(settle.interval);
    }
}

/// What loads and unloads the service; launchd or systemd in use, a fake in tests.
pub(crate) trait Manager {
    /// Stop and unload the service, and confirm it. Absence is `Ok(WasAbsent)`;
    /// a service that may still be running, or a state that cannot be read, is
    /// an error.
    fn unload(&self) -> Result<Unloaded, ServiceError>;
    /// Load (and start) the definition at `path`.
    fn load(&self, path: &Path) -> Result<(), ServiceError>;
    /// One query of the job's current state; it never changes anything.
    fn state(&self) -> JobState;
}

fn ran(output: Result<QueryOutput, String>) -> Result<QueryOutput, ServiceError> {
    match output {
        Ok(output) if output.code == Some(0) => Ok(output),
        Ok(output) => Err(ServiceError::Failed(summary(&output))),
        Err(error) => Err(ServiceError::Failed(error)),
    }
}

fn detail_of(attempt: &Result<QueryOutput, ServiceError>) -> String {
    attempt
        .as_ref()
        .err()
        .map_or_else(String::new, |error| format!(" ({error})"))
}

pub(crate) struct Launchd<'a> {
    domain: String,
    label: &'a str,
    runner: &'a Runner,
    clock: &'a dyn Clock,
    settle: Settle,
}
impl Manager for Launchd<'_> {
    fn unload(&self) -> Result<Unloaded, ServiceError> {
        let target = format!("{}/{}", self.domain, self.label);
        let bootout = ran((self.runner)("launchctl", &["bootout", &target]));
        // A refused bootout gets one query: there is no teardown to wait for.
        let state = if bootout.is_ok() {
            settle_state(&|| self.state(), self.clock, self.settle)
        } else {
            self.state()
        };
        confirm_unloaded(bootout.is_ok(), state, &detail_of(&bootout))
    }
    fn state(&self) -> JobState {
        let target = format!("{}/{}", self.domain, self.label);
        match (self.runner)("launchctl", &["print", &target]) {
            Ok(output) => parse_launchctl_print(&output, self.label),
            Err(error) => JobState::Indeterminate(error),
        }
    }
    fn load(&self, path: &Path) -> Result<(), ServiceError> {
        ran((self.runner)(
            "launchctl",
            &["bootstrap", &self.domain, &path.display().to_string()],
        ))
        .map(drop)
    }
}

pub(crate) struct Systemd<'a> {
    unit: &'a str,
    runner: &'a Runner,
    clock: &'a dyn Clock,
    settle: Settle,
}
impl Manager for Systemd<'_> {
    fn unload(&self) -> Result<Unloaded, ServiceError> {
        let disable = ran((self.runner)(
            "systemctl",
            &["--user", "disable", "--now", self.unit],
        ));
        let state = if disable.is_ok() {
            settle_state(&|| self.state(), self.clock, self.settle)
        } else {
            self.state()
        };
        confirm_unloaded(disable.is_ok(), state, &detail_of(&disable))
    }
    fn state(&self) -> JobState {
        match (self.runner)(
            "systemctl",
            &[
                "--user",
                "show",
                self.unit,
                "--property=LoadState,ActiveState,MainPID",
            ],
        ) {
            Ok(output) => parse_systemctl_show(&output),
            Err(error) => JobState::Indeterminate(error),
        }
    }
    fn load(&self, _path: &Path) -> Result<(), ServiceError> {
        ran((self.runner)("systemctl", &["--user", "daemon-reload"]))?;
        ran((self.runner)(
            "systemctl",
            &["--user", "enable", "--now", self.unit],
        ))
        .map(drop)
    }
}

/// The definition currently on disk: `None` only when it is confirmed absent.
/// Any other read failure is an error, never an absent definition.
pub(crate) fn read_definition(path: &Path) -> Result<Option<Vec<u8>>, ServiceError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_failed("read", path, error)),
    }
}

/// Replace `path` atomically: write a private sibling, flush it, rename it over
/// the old definition, then flush the directory. A failure before the rename
/// leaves the old bytes in place; a failure after it (the directory flush) has
/// already switched the file, which is why callers check what is on disk.
pub(crate) fn replace_durably(path: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    let parent = path
        .parent()
        .ok_or_else(|| ServiceError::Failed(format!("{} has no parent", path.display())))?;
    std::fs::create_dir_all(parent).map_err(|e| io_failed("create", parent, e))?;
    let temp = parent.join(format!(
        ".{}.{}-{}.tmp",
        path.file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        std::process::id(),
        now_ns()
    ));
    let written = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // The definition can carry configured BRUHS_* credentials.
            options.mode(0o600);
        }
        use std::io::Write;
        let mut file = options
            .open(&temp)
            .map_err(|e| io_failed("write", &temp, e))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| io_failed("write", &temp, e))?;
        std::fs::rename(&temp, path).map_err(|e| io_failed("replace", path, e))?;
        sync_dir(parent)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

fn remove_durably(path: &Path) -> Result<(), ServiceError> {
    match std::fs::remove_file(path) {
        Ok(()) => path.parent().map_or(Ok(()), sync_dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_failed("remove", path, error)),
    }
}

/// Writes a definition file; `replace_durably` in use, injected in tests.
pub(crate) type DefinitionWriter<'a> = dyn Fn(&Path, &[u8]) -> Result<(), ServiceError> + 'a;

/// Put the definition back to exactly `previous` (or its absence). Checks the
/// disk rather than trusting the writer's result, since a writer can switch the
/// file and still fail afterwards.
fn restore_definition(
    path: &Path,
    previous: Option<&[u8]>,
    write: &DefinitionWriter<'_>,
) -> Result<(), ServiceError> {
    // A read that fails for any reason but absence settles nothing: report it.
    if read_definition(path)?.as_deref() == previous {
        return Ok(());
    }
    let restored = match previous {
        Some(old) => write(path, old),
        None => remove_durably(path),
    };
    let matches = read_definition(path)?.as_deref() == previous;
    match (restored, matches) {
        // The bytes are right even if a late flush complained.
        (_, true) => Ok(()),
        (Err(error), false) => Err(error),
        (Ok(()), false) => Err(ServiceError::Failed(format!(
            "{} does not hold the previous service setup after restoring it.",
            path.display()
        ))),
    }
}

fn compound(error: ServiceError, undo: Result<(), ServiceError>, restored: &str) -> ServiceError {
    match undo {
        Ok(()) => ServiceError::Failed(format!("{error} {restored}")),
        Err(undo) => ServiceError::Failed(format!(
            "{error} Restoring the previous service setup also failed: {undo}"
        )),
    }
}

/// Switch the service to `new` at `path`. Every failure after the first change
/// is undone, or reported together with why it could not be:
/// - write fails: the definition is restored on disk (the writer may already
///   have switched it); the manager is not touched.
/// - the old service cannot be confirmed stopped: the old definition is put back.
///   One new query then decides: only a confirmed absent or inactive job lets
///   that restored definition load again; a running or unknown job is left as
///   it is, so a duplicate is never loaded.
/// - the new definition fails to load: it is unloaded; once that is confirmed
///   the old definition is restored and loaded again. If the new one cannot be
///   confirmed stopped, everything is left as it is and reported.
pub(crate) fn switch_definition(
    manager: &dyn Manager,
    path: &Path,
    new: &[u8],
    previous: Option<&[u8]>,
    write: &DefinitionWriter<'_>,
) -> Result<(), ServiceError> {
    const RESTORED: &str = "The previous service setup was restored.";
    if let Err(error) = write(path, new) {
        return Err(compound(
            error,
            restore_definition(path, previous, write),
            RESTORED,
        ));
    }
    if let Err(error) = manager.unload() {
        let restored = restore_definition(path, previous, write);
        // Only a new confirmation that the old job is gone allows reloading it.
        let mut follow_up_query_error = None;
        let reloaded = match (&restored, previous) {
            (Ok(()), Some(_)) => match manager.state() {
                JobState::NotLoaded | JobState::Inactive => Some(manager.load(path)),
                JobState::Running => None,
                JobState::Indeterminate(why) => {
                    follow_up_query_error = Some(why);
                    None
                }
            },
            _ => None,
        };
        return Err(match reloaded {
            Some(Ok(())) => ServiceError::Failed(format!(
                "{error} The old service then stopped, so the previous service setup was restored and loaded again."
            )),
            Some(Err(load)) => ServiceError::Failed(format!(
                "{error} The old service then stopped and the previous service setup was restored, but loading it again failed: {load}"
            )),
            None => {
                let kept = compound(
                    error,
                    restored,
                    "The previous service definition was kept for the service that may still be running; nothing new was loaded.",
                );
                match follow_up_query_error {
                    Some(why) => ServiceError::Failed(format!(
                        "{kept} The follow-up service state could not be confirmed ({why})."
                    )),
                    None => kept,
                }
            }
        });
    }
    let Err(error) = manager.load(path) else {
        return Ok(());
    };
    if let Err(stop) = manager.unload() {
        return Err(ServiceError::Failed(format!(
            "{error} The new service could not be confirmed stopped, so nothing was rolled back: {stop}"
        )));
    }
    let undo = restore_definition(path, previous, write).and_then(|()| match previous {
        Some(_) => manager.load(path),
        None => Ok(()),
    });
    Err(compound(error, undo, RESTORED))
}

/// Remove the service, keeping its definition and releases unless the manager
/// confirms it is stopped (or was never loaded).
pub(crate) fn uninstall(
    lock: &HomeLock,
    manager: &dyn Manager,
    home: &Path,
    path: &Path,
) -> Result<Unloaded, ServiceError> {
    let outcome = manager.unload().map_err(|error| {
        ServiceError::Failed(format!(
            "{error} The service definition and its files were kept; try again."
        ))
    })?;
    remove_durably(path)?;
    // Only owned releases go; logs and other app data stay.
    prune_releases(lock, home, &[]);
    Ok(outcome)
}

/// Who is asking for the status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// A running server answering `/api/service`; it is the process on the
    /// port, so it never probes itself.
    Server { pid: u32 },
    /// The `service` command, which probes the port once.
    Cli { port: u16 },
}

/// What answered a readiness probe on the port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Responder {
    /// Nothing answered in time.
    Silent,
    /// Something answered without saying which process it is.
    Unidentified,
    /// A bruhs-server that named its process.
    Process(u32),
}

pub fn status(asker: Asker) -> BackgroundService {
    let path = match definition_path() {
        Ok(path) => path,
        Err(error) => {
            return BackgroundService {
                detail: error.to_string(),
                debug_build: cfg!(debug_assertions),
                ..BackgroundService::default()
            }
        }
    };
    let installed = path.is_file();
    let manager = installed.then(manager_state).flatten();
    let loaded = manager.is_some();
    let service_pid = manager.flatten();
    let binary = installed.then(|| installed_binary(&path)).flatten();
    let reactive_protocol = binary.as_deref().and_then(|binary| {
        let manifest = read_manifest(Path::new(binary).parent()?)?;
        Some(manifest.reactive_protocol)
    });
    let log_path = installed
        .then(service_log)
        .flatten()
        .map(|path| path.display().to_string());
    let responder = match asker {
        Asker::Server { pid } => Responder::Process(pid),
        // Only worth a probe when the service has a process to find.
        Asker::Cli { port } if service_pid.is_some() => probe(port),
        Asker::Cli { .. } => Responder::Silent,
    };
    let readiness = readiness(installed, loaded, service_pid, responder);
    BackgroundService {
        supported: true,
        installed,
        loaded,
        binary,
        detail: readiness.detail(log_path.as_deref(), asker),
        serving: readiness == Readiness::Serving,
        service_pid,
        responder_pid: match responder {
            Responder::Process(pid) => Some(pid),
            _ => None,
        },
        log_path,
        reactive_protocol,
        debug_build: cfg!(debug_assertions),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Readiness {
    NotInstalled,
    /// Installed, but the service manager has not loaded it.
    Waiting,
    /// Loaded without a running process (failed start, retrying).
    NotRunning,
    /// The service has a process, but another server holds the port.
    PortHeld,
    /// The service has a process, but nothing answers on the port.
    Silent,
    /// Something answers, but it does not identify itself.
    Unverified,
    Serving,
}

/// Serving needs the service's own nonzero process to be the one answering;
/// a missing, zero or different process never counts.
fn readiness(
    installed: bool,
    loaded: bool,
    service_pid: Option<u32>,
    responder: Responder,
) -> Readiness {
    if !installed {
        return Readiness::NotInstalled;
    }
    if !loaded {
        return Readiness::Waiting;
    }
    let Some(service) = service_pid.filter(|pid| *pid != 0) else {
        return Readiness::NotRunning;
    };
    match responder {
        Responder::Process(pid) if pid != 0 && pid == service => Readiness::Serving,
        Responder::Process(_) => Readiness::PortHeld,
        Responder::Unidentified => Readiness::Unverified,
        Responder::Silent => Readiness::Silent,
    }
}

impl Readiness {
    fn detail(self, log: Option<&str>, asker: Asker) -> String {
        let see_log = log.map_or_else(String::new, |log| format!(" Its log is at {log}."));
        let address = match asker {
            Asker::Cli { port } => format!("127.0.0.1:{port}"),
            Asker::Server { .. } => "its port".into(),
        };
        match self {
            Self::NotInstalled => "Automations stop when this server stops.".into(),
            Self::Waiting => {
                "Installed, waiting to start. It takes over once the running server exits.".into()
            }
            Self::NotRunning => match asker {
                // Expected while this server holds the port.
                Asker::Server { .. } => {
                    "Installed. The service starts once this server exits.".into()
                }
                Asker::Cli { .. } => format!(
                    "Installed, but the service is not running. It retries every 30 seconds.{see_log}"
                ),
            },
            Self::PortHeld => match asker {
                Asker::Server { .. } => {
                    "Installed. The service takes over once this server exits.".into()
                }
                Asker::Cli { .. } => format!(
                    "Installed, but another server holds {address}. The service takes over once it exits."
                ),
            },
            Self::Silent => format!(
                "Installed and started, but it is not answering on {address}.{see_log}"
            ),
            Self::Unverified => format!(
                "Installed and started, but its readiness is unverified: something answers on {address} without naming its process.{see_log}"
            ),
            Self::Serving => {
                "Automations keep running after the app quits and start at login.".into()
            }
        }
    }
}

/// `None` when the manager does not have the service loaded; otherwise the
/// loaded state with its process, if it reports one.
fn manager_state() -> Option<Option<u32>> {
    if cfg!(target_os = "macos") {
        let domain = gui_domain().ok()?;
        let printed = run("launchctl", &["print", &format!("{domain}/{LABEL}")]).ok()?;
        Some(launchd_pid(&printed))
    } else {
        run("systemctl", &["--user", "is-active", "--quiet", UNIT]).ok()?;
        let main = run(
            "systemctl",
            &["--user", "show", "--property=MainPID", "--value", UNIT],
        )
        .ok();
        Some(main.and_then(|text| positive_pid(text.trim())))
    }
}

/// The job's own `pid = N` line from `launchctl print` (the first one; nested
/// sections come later).
fn launchd_pid(printed: &str) -> Option<u32> {
    printed
        .lines()
        .find_map(|line| line.trim().strip_prefix("pid = "))
        .and_then(positive_pid)
}

fn positive_pid(text: &str) -> Option<u32> {
    text.parse::<u32>().ok().filter(|pid| *pid != 0)
}

fn service_log() -> Option<PathBuf> {
    cfg!(target_os = "macos")
        .then(|| log_dir().ok())
        .flatten()
        .map(|dir| dir.join("bruhs-server.service.log"))
}

/// One bounded request to the loopback port. Only a well-formed status that
/// names its process identifies the responder.
fn probe(port: u16) -> Responder {
    probe_within(
        std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        PROBE_BUDGET,
    )
}

/// The whole probe (connect, request and every read) shares one deadline, so
/// a responder that drips bytes or keeps the connection open cannot hold the
/// command past `budget`; `PROBE_LIMIT` separately caps the bytes kept.
fn probe_within(address: std::net::SocketAddr, budget: std::time::Duration) -> Responder {
    use std::io::{ErrorKind, Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + budget;
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
    };
    let Some(left) = remaining() else {
        return Responder::Silent;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&address, left.min(Duration::from_secs(1)))
    else {
        return Responder::Silent;
    };
    let Some(left) = remaining() else {
        return Responder::Silent;
    };
    let port = address.port();
    let request = format!(
        "GET /api/service HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    if stream.set_write_timeout(Some(left)).is_err()
        || stream.write_all(request.as_bytes()).is_err()
    {
        return Responder::Silent;
    }
    let mut response = Vec::new();
    let mut buffer = [0_u8; 4096];
    while response.len() < PROBE_LIMIT {
        // Each read gets only what is left of the shared deadline.
        let Some(left) = remaining() else { break };
        if stream.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let room = PROBE_LIMIT - response.len();
                response.extend_from_slice(&buffer[..read.min(room)]);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    // A deadline can still leave a complete response behind; judge the bytes.
    if response.is_empty() {
        Responder::Silent
    } else {
        responder_from(&response)
    }
}

/// Total time the `service status` probe may take.
const PROBE_BUDGET: std::time::Duration = std::time::Duration::from_secs(3);
/// Bytes of the response kept for judging.
const PROBE_LIMIT: usize = 64 * 1024;

fn responder_from(response: &[u8]) -> Responder {
    let text = String::from_utf8_lossy(response);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Responder::Unidentified;
    };
    let ok = head
        .lines()
        .next()
        .is_some_and(|status| status.split_whitespace().nth(1) == Some("200"));
    let chunked = head.lines().any(|line| {
        line.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
    });
    if !ok || chunked {
        return Responder::Unidentified;
    }
    serde_json::from_str::<BackgroundService>(body.trim())
        .ok()
        .and_then(|status| status.responder_pid)
        .filter(|pid| *pid != 0)
        .map_or(Responder::Unidentified, Responder::Process)
}

fn installed_binary(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    if cfg!(target_os = "macos") {
        let after = text.split("<key>ProgramArguments</key>").nth(1)?;
        let start = after.find("<string>")? + "<string>".len();
        let end = after[start..].find("</string>")? + start;
        Some(
            after[start..end]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\""),
        )
    } else {
        text.lines()
            .find_map(|line| line.strip_prefix("ExecStart="))
            .map(|value| value.trim_matches('"').to_owned())
    }
}

pub fn apply(
    action: BackgroundServiceAction,
    asker: Asker,
) -> Result<BackgroundService, ServiceError> {
    let path = definition_path()?;
    let home = service_home()?;
    // Held across staging, the definition switch and pruning.
    let lock = lock_home(&home, LOCK_WAIT)?;
    let manager: Box<dyn Manager> = if cfg!(target_os = "macos") {
        Box::new(Launchd {
            domain: gui_domain()?,
            label: LABEL,
            runner: &real_runner,
            clock: &REAL_CLOCK,
            settle: SETTLE,
        })
    } else {
        Box::new(Systemd {
            unit: UNIT,
            runner: &real_runner,
            clock: &REAL_CLOCK,
            settle: SETTLE,
        })
    };
    match action {
        BackgroundServiceAction::Install => {
            let source = std::env::current_exe()
                .and_then(std::fs::canonicalize)
                .map_err(|error| {
                    ServiceError::Failed(format!("Could not find this server binary: {error}"))
                })?;
            // The service runs its own verified copy, never the installing binary.
            let release = stage_release(&lock, &home, &source)?;
            // Unknown is not absent: an unreadable definition stops the install
            // before anything is overwritten.
            let previous = read_definition(&path)?;
            let previous_release =
                installed_binary(&path).and_then(|binary| release_of(&home, Path::new(&binary)));
            let env = environment();
            let definition = if cfg!(target_os = "macos") {
                let logs = log_dir()?;
                std::fs::create_dir_all(&logs)
                    .map_err(|error| ServiceError::Failed(error.to_string()))?;
                launchd_plist(&release.binary, &env, &logs)
            } else {
                systemd_unit(&release.binary, &env)
            };
            switch_definition(
                manager.as_ref(),
                &path,
                definition.as_bytes(),
                previous.as_deref(),
                &replace_durably,
            )?;
            // Keep this release and the one before it, for rollback.
            let mut keep = vec![release.dir.as_path()];
            keep.extend(previous_release.as_deref());
            prune_releases(&lock, &home, &keep);
        }
        BackgroundServiceAction::Uninstall => {
            uninstall(&lock, manager.as_ref(), &home, &path)?;
            if cfg!(target_os = "linux") {
                let _ = run("systemctl", &["--user", "daemon-reload"]);
            }
        }
    }
    drop(lock);
    Ok(status(asker))
}

/// `bruhs-server service install|uninstall|status`. Returns an exit code when handled.
pub fn cli() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("service") {
        return None;
    }
    let asker = Asker::Cli {
        port: crate::config::Config::from_env()
            .map_or(crate::config::DEFAULT_PORT, |config| config.port),
    };
    let result = match args.next().as_deref() {
        Some("install") => apply(BackgroundServiceAction::Install, asker),
        Some("uninstall") => apply(BackgroundServiceAction::Uninstall, asker),
        Some("status") | None => Ok(status(asker)),
        Some(other) => {
            eprintln!("Unknown service command “{other}”. Use install, uninstall or status.");
            return Some(2);
        }
    };
    match result {
        Ok(status) => {
            println!("{}", status.detail);
            if let Some(binary) = status.binary {
                println!("Binary: {binary}");
            }
            if let Some(pid) = status.service_pid {
                println!("Service process: {pid}");
            }
            Some(0)
        }
        Err(error) => {
            eprintln!("{error}");
            Some(1)
        }
    }
}

#[cfg(test)]
mod tests;
