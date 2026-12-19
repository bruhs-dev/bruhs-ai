use super::*;
use std::collections::BTreeMap;

#[test]
fn definitions_escape_values_and_restart_only_on_failure() {
    let env = vec![
        ("BRUHS_MEETING_DB".to_owned(), "/Apps/<b&r>/web".to_owned()),
        ("PATH".to_owned(), "/usr/bin:/opt/100%".to_owned()),
    ];
    let plist = launchd_plist(
        Path::new("/Apps/bruhs \"x\"/bruhs-server"),
        &env,
        Path::new("/logs"),
    );
    assert!(plist.contains("<string>/Apps/&lt;b&amp;r&gt;/web</string>"));
    assert!(plist.contains("<string>/Apps/bruhs &quot;x&quot;/bruhs-server</string>"));
    assert!(plist.contains("<key>SuccessfulExit</key>\n\t\t<false/>"));
    let unit = systemd_unit(Path::new("/opt/bruhs/bruhs-server"), &env);
    assert!(unit.contains("Environment=\"PATH=/usr/bin:/opt/100%%\""));
    assert!(unit.contains("Restart=on-failure"));
}

#[test]
fn only_the_services_own_answering_process_counts_as_serving() {
    use Readiness::{NotInstalled, NotRunning, PortHeld, Serving, Silent, Unverified, Waiting};
    let process = Responder::Process;
    assert_eq!(readiness(false, false, None, process(7)), NotInstalled);
    assert_eq!(readiness(true, false, None, process(7)), Waiting);
    // Loaded without a process, or with pid 0, is not running.
    assert_eq!(readiness(true, true, None, process(7)), NotRunning);
    assert_eq!(readiness(true, true, Some(0), process(0)), NotRunning);
    // Matching, mismatched and zero responders.
    assert_eq!(readiness(true, true, Some(7), process(7)), Serving);
    assert_eq!(readiness(true, true, Some(7), process(8)), PortHeld);
    assert_eq!(readiness(true, true, Some(7), process(0)), PortHeld);
    // Silence and an answer without identity never establish serving.
    assert_eq!(readiness(true, true, Some(7), Responder::Silent), Silent);
    assert_eq!(
        readiness(true, true, Some(7), Responder::Unidentified),
        Unverified
    );
}

#[test]
fn readiness_wording_never_claims_a_stuck_service_is_running() {
    let cli = Asker::Cli { port: 3001 };
    let server = Asker::Server { pid: 1 };
    let log = Some("/logs/bruhs-server.service.log");
    assert_eq!(
        Readiness::Serving.detail(log, cli),
        "Automations keep running after the app quits and start at login."
    );
    assert_eq!(
            Readiness::Silent.detail(log, cli),
            "Installed and started, but it is not answering on 127.0.0.1:3001. Its log is at /logs/bruhs-server.service.log."
        );
    assert!(Readiness::Unverified
        .detail(None, cli)
        .contains("readiness is unverified"));
    assert_eq!(
        Readiness::PortHeld.detail(log, server),
        "Installed. The service takes over once this server exits."
    );
    for state in [
        Readiness::Waiting,
        Readiness::NotRunning,
        Readiness::PortHeld,
        Readiness::Silent,
        Readiness::Unverified,
    ] {
        for asker in [cli, server] {
            assert!(!state.detail(log, asker).contains("keep running"));
        }
    }
}

#[test]
fn the_job_pid_is_read_from_launchctl_and_zero_means_none() {
    let printed = "gui/501/dev.bruhs.server = {\n\tactive count = 1\n\tstate = running\n\tpid = 44689\n\tendpoints = {\n\t\tpid = 1\n\t}\n}";
    assert_eq!(launchd_pid(printed), Some(44689));
    assert_eq!(launchd_pid("\tstate = waiting\n"), None);
    assert_eq!(launchd_pid("\tpid = 0\n"), None);
    assert_eq!(positive_pid("0"), None);
    assert_eq!(positive_pid("x"), None);
}

#[test]
fn a_probe_identifies_only_well_formed_statuses_that_name_their_process() {
    let response = |status: &str, headers: &str, body: &str| {
        format!("HTTP/1.1 {status}\r\ncontent-type: application/json{headers}\r\n\r\n{body}")
            .into_bytes()
    };
    let current = r#"{"supported":true,"installed":true,"loaded":true,"detail":"x","serving":true,"responder_pid":44689}"#;
    assert_eq!(
        responder_from(&response("200 OK", "", current)),
        Responder::Process(44689)
    );
    // An older server's status has no identity: readiness is unverified.
    let old = r#"{"supported":true,"installed":true,"loaded":true,"binary":null,"detail":"x"}"#;
    assert_eq!(
        responder_from(&response("200 OK", "", old)),
        Responder::Unidentified
    );
    let zero =
        r#"{"supported":true,"installed":true,"loaded":true,"detail":"x","responder_pid":0}"#;
    assert_eq!(
        responder_from(&response("200 OK", "", zero)),
        Responder::Unidentified
    );
    for bad in [
        response("404 Not Found", "", current),
        response("200 OK", "\r\ntransfer-encoding: chunked", current),
        response("200 OK", "", "not json"),
        b"HTTP/1.1 200 OK".to_vec(),
    ] {
        assert_eq!(responder_from(&bad), Responder::Unidentified);
    }
}

#[test]
fn older_status_json_reads_with_safe_defaults() {
    let old: BackgroundService = serde_json::from_str(
        r#"{"supported":true,"installed":true,"loaded":true,"binary":"/b","detail":"x"}"#,
    )
    .unwrap();
    assert!(old.loaded);
    assert!(!old.serving, "loaded never implies serving");
    assert_eq!(
        (old.service_pid, old.responder_pid, old.log_path),
        (None, None, None)
    );
    assert!(!old.debug_build, "an older server reads as a release");
}

#[test]
fn the_status_says_whether_this_server_is_a_debug_build() {
    let status = status(Asker::Server {
        pid: std::process::id(),
    });
    assert_eq!(status.debug_build, cfg!(debug_assertions));
}

#[test]
fn a_closed_port_is_silence_not_an_unverified_answer() {
    // Bind and drop to find a port nothing listens on.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .unwrap();
    assert_eq!(probe(port), Responder::Silent);
}

/// A loopback responder that reads the request, then runs `respond`.
fn responder(respond: impl FnOnce(std::net::TcpStream) + Send + 'static) -> std::net::SocketAddr {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            respond(stream);
        }
    });
    address
}

#[test]
fn a_dripping_responder_cannot_hold_the_probe_past_its_deadline() {
    use std::io::Write;
    use std::time::{Duration, Instant};
    // One byte every 50 ms for 10 s: each read succeeds, so only an
    // overall deadline ends the probe.
    let address = responder(|mut stream| {
        for _ in 0..200 {
            if stream.write_all(b"H").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let started = Instant::now();
    let result = probe_within(address, Duration::from_millis(500));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(2), "probe took {took:?}");
    // Bytes arrived but never a status naming its process.
    assert_eq!(result, Responder::Unidentified);
}

#[test]
fn a_complete_answer_on_a_kept_open_connection_still_identifies_its_process() {
    use std::io::Write;
    use std::time::{Duration, Instant};
    let address = responder(|mut stream| {
        let body = r#"{"supported":true,"installed":true,"loaded":true,"detail":"x","responder_pid":4242}"#;
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        // Ignore Connection: close and keep the socket open.
        std::thread::sleep(Duration::from_secs(5));
    });
    let started = Instant::now();
    let result = probe_within(address, Duration::from_millis(500));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(result, Responder::Process(4242));
}

#[test]
fn a_responder_that_accepts_but_never_writes_is_silence() {
    use std::time::Duration;
    let address = responder(|_stream| std::thread::sleep(Duration::from_secs(5)));
    assert_eq!(
        probe_within(address, Duration::from_millis(300)),
        Responder::Silent
    );
}

/// A fake install source: a "binary" placed under a folder named like a
/// protected one.
fn source(root: &Path, binary_bytes: &[u8]) -> PathBuf {
    let base = root.join("Documents/project/target/debug");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("bruhs-server"), binary_bytes).unwrap();
    base.join("bruhs-server")
}

fn tree_bytes(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for path in walk_all(root) {
        if is_real_file(&path) {
            out.insert(path.display().to_string(), std::fs::read(&path).unwrap());
        }
    }
    out
}
fn walk_all(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    if is_real_dir(root) {
        for entry in std::fs::read_dir(root).unwrap().flatten() {
            out.extend(walk_all(&entry.path()));
        }
    }
    out
}

fn lock(home: &Path) -> HomeLock {
    lock_home(home, std::time::Duration::from_secs(1)).unwrap()
}

#[test]
fn a_release_is_an_independent_verified_executable_copy() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("app-data/service");
    let binary = source(temp.path(), b"server v1");
    let release = stage_release(&lock(&home), &home, &binary).unwrap();
    assert!(release.dir.starts_with(home.join("releases")));
    assert!(!release.binary.starts_with(temp.path().join("Documents")));
    assert_eq!(std::fs::read(&release.binary).unwrap(), b"server v1");
    std::fs::write(&binary, b"rebuilt").unwrap();
    assert_eq!(std::fs::read(&release.binary).unwrap(), b"server v1");
    assert!(is_executable(&release.binary));
    assert!(
        !release.dir.join(STAGING_MARKER).exists(),
        "marker removed when complete"
    );
    let manifest = read_manifest(&release.dir).unwrap();
    assert!(verify_release(&release.dir, &manifest));
    assert_eq!(
        manifest.reactive_protocol,
        bruhs_models::crew::CREW_PROTOCOL
    );
}

#[test]
fn a_manifest_without_the_protocol_reads_as_zero() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let release = stage_release(&lock(&home), &home, &binary).unwrap();
    let file = release.dir.join(RELEASE_MANIFEST);
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    value.as_object_mut().unwrap().remove("reactive_protocol");
    std::fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(read_manifest(&release.dir).unwrap().reactive_protocol, 0);
}

#[test]
fn the_same_files_reuse_the_release_and_leave_no_staging() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let first = stage_release(&held, &home, &binary).unwrap();
    let second = stage_release(&held, &home, &binary).unwrap();
    assert_eq!(first, second);
    assert_eq!(std::fs::read_dir(home.join("releases")).unwrap().count(), 1);
}

#[test]
fn an_owned_release_that_no_longer_verifies_is_replaced() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let release = stage_release(&held, &home, &binary).unwrap();
    std::fs::write(&release.binary, b"changed").unwrap();
    let again = stage_release(&held, &home, &binary).unwrap();
    assert_eq!(std::fs::read(&again.binary).unwrap(), b"server v1");
}

#[cfg(unix)]
#[test]
fn a_non_executable_or_linked_release_boundary_is_not_trusted() {
    use std::os::unix::fs::PermissionsExt;
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let release = stage_release(&held, &home, &binary).unwrap();
    let manifest = read_manifest(&release.dir).unwrap();
    // Not executable: rejected, then repaired by staging again.
    std::fs::set_permissions(&release.binary, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!verify_release(&release.dir, &manifest));
    let again = stage_release(&held, &home, &binary).unwrap();
    assert!(is_executable(&again.binary));
    // A linked binary or manifest never verifies.
    for part in [RELEASE_BINARY, RELEASE_MANIFEST] {
        let probe = temp.path().join(format!("probe-{part}"));
        std::fs::create_dir_all(&probe).unwrap();
        for file in [RELEASE_BINARY, RELEASE_MANIFEST] {
            std::fs::copy(again.dir.join(file), probe.join(file)).unwrap();
        }
        std::fs::set_permissions(
            probe.join(RELEASE_BINARY),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let target = again.dir.join(part);
        let _ = std::fs::remove_dir_all(probe.join(part));
        let _ = std::fs::remove_file(probe.join(part));
        std::os::unix::fs::symlink(&target, probe.join(part)).unwrap();
        assert!(!verify_release(&probe, &manifest), "{part} link");
    }
    // A linked release directory is not ours either.
    let linked = temp.path().join("linked-release");
    std::os::unix::fs::symlink(&again.dir, &linked).unwrap();
    assert!(read_manifest(&linked).is_none());
    assert!(!verify_release(&linked, &manifest));
}

#[test]
fn a_foreign_directory_at_the_release_name_stays_byte_exact() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let release = stage_release(&held, &home, &binary).unwrap();
    // Replace our release with an unmarked directory at the same name.
    std::fs::remove_dir_all(&release.dir).unwrap();
    std::fs::create_dir_all(release.dir.join("notes")).unwrap();
    std::fs::write(release.dir.join("notes/keep.txt"), b"mine").unwrap();
    let before = tree_bytes(&release.dir);
    let error = stage_release(&held, &home, &binary).unwrap_err();
    assert!(error.to_string().contains("left untouched"), "{error}");
    assert_eq!(tree_bytes(&release.dir), before);
    let leftovers: Vec<_> = std::fs::read_dir(home.join("releases"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn a_failed_stage_leaves_nothing_behind() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let missing = temp.path().join("no-such-binary");
    assert!(stage_release(&lock(&home), &home, &missing).is_err());
    let left = std::fs::read_dir(home.join("releases")).map_or(0, |entries| entries.count());
    assert_eq!(left, 0);
}

#[test]
fn pruning_uses_markers_not_names_and_spares_live_staging() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let old = stage_release(&held, &home, &binary).unwrap();
    std::fs::write(&binary, b"server v2").unwrap();
    let previous = stage_release(&held, &home, &binary).unwrap();
    std::fs::write(&binary, b"server v3").unwrap();
    let current = stage_release(&held, &home, &binary).unwrap();
    let releases = home.join("releases");
    let marker = |pid: u32| {
        serde_json::to_vec(&StagingMarker {
            owner: OWNER.into(),
            pid,
            started_ns: 1,
        })
        .unwrap()
    };
    // Named like ours but unmarked: never removed.
    let named_only = releases.join(".staging-1-2");
    std::fs::create_dir_all(&named_only).unwrap();
    std::fs::write(named_only.join("data"), b"x").unwrap();
    // Marked by a live process (this test): spared.
    let live = releases.join(".staging-live");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join(STAGING_MARKER), marker(std::process::id())).unwrap();
    // Marked by a process that no longer exists: ours to remove.
    let dead = releases.join("anything-dead");
    std::fs::create_dir_all(&dead).unwrap();
    std::fs::write(dead.join(STAGING_MARKER), marker(u32::MAX - 7)).unwrap();
    // A plain foreign directory and a foreign file.
    let foreign = releases.join("notes");
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::write(releases.join("readme.txt"), b"keep").unwrap();
    let before = tree_bytes(&named_only);
    let removed = prune_releases(
        &held,
        &home,
        &[current.dir.as_path(), previous.dir.as_path()],
    );
    assert!(
        removed.contains(&old.dir) && removed.contains(&dead),
        "{removed:?}"
    );
    assert!(current.dir.exists() && previous.dir.exists());
    assert!(live.exists() && foreign.exists() && releases.join("readme.txt").exists());
    assert_eq!(tree_bytes(&named_only), before);
    prune_releases(&held, &home, &[]);
    assert!(!current.dir.exists() && !previous.dir.exists());
    assert!(named_only.exists() && live.exists() && foreign.exists());
}

#[test]
fn a_second_installer_waits_for_the_home_lock_and_then_gives_up() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let held = lock(&home);
    let started = std::time::Instant::now();
    let error = lock_home(&home, std::time::Duration::from_millis(300))
        .err()
        .unwrap();
    assert!(
        error.to_string().contains("Another service install"),
        "{error}"
    );
    assert!(started.elapsed() >= std::time::Duration::from_millis(300));
    drop(held);
    assert!(lock_home(&home, std::time::Duration::from_millis(300)).is_ok());
}

#[test]
fn only_a_definition_pointing_into_an_owned_release_counts_for_rollback() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let binary = source(temp.path(), b"server v1");
    let release = stage_release(&lock(&home), &home, &binary).unwrap();
    assert_eq!(
        release_of(&home, &release.binary),
        Some(release.dir.clone())
    );
    assert_eq!(release_of(&home, &binary), None);
}

/// Records calls; loads fail while `fail_loads` > 0, and unloads return the
/// queued outcomes in order (then `Stopped`).
#[derive(Default)]
struct FakeManager {
    calls: std::cell::RefCell<Vec<String>>,
    fail_loads: std::cell::Cell<u32>,
    unloads: std::cell::RefCell<std::collections::VecDeque<Result<Unloaded, String>>>,
    /// Answers to `state()`, in order; `Running` once empty (the cautious answer).
    states: std::cell::RefCell<std::collections::VecDeque<JobState>>,
    /// `state()` calls, kept apart from `calls` so earlier call-order checks hold.
    queries: std::cell::Cell<u32>,
}
impl FakeManager {
    fn failing_loads(count: u32) -> Self {
        Self {
            fail_loads: std::cell::Cell::new(count),
            ..Self::default()
        }
    }
    fn with_states(self, states: Vec<JobState>) -> Self {
        *self.states.borrow_mut() = states.into();
        self
    }
    fn with_unloads(self, outcomes: Vec<Result<Unloaded, &str>>) -> Self {
        *self.unloads.borrow_mut() = outcomes
            .into_iter()
            .map(|outcome| outcome.map_err(str::to_owned))
            .collect();
        self
    }
}
impl Manager for FakeManager {
    fn unload(&self) -> Result<Unloaded, ServiceError> {
        self.calls.borrow_mut().push("unload".into());
        match self.unloads.borrow_mut().pop_front() {
            Some(Err(message)) => Err(ServiceError::Failed(message)),
            Some(Ok(outcome)) => Ok(outcome),
            None => Ok(Unloaded::Stopped),
        }
    }
    fn load(&self, path: &Path) -> Result<(), ServiceError> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        self.calls.borrow_mut().push(format!("load {text}"));
        if self.fail_loads.get() > 0 {
            self.fail_loads.set(self.fail_loads.get() - 1);
            return Err(ServiceError::Failed("load refused.".into()));
        }
        Ok(())
    }
    fn state(&self) -> JobState {
        self.queries.set(self.queries.get() + 1);
        self.states
            .borrow_mut()
            .pop_front()
            .unwrap_or(JobState::Running)
    }
}

/// A clock that advances when asked to sleep, so waits cost no real time.
struct FakeClock {
    base: std::time::Instant,
    elapsed: std::cell::Cell<std::time::Duration>,
    sleeps: std::cell::Cell<u32>,
}
impl FakeClock {
    fn new() -> Self {
        Self {
            base: std::time::Instant::now(),
            elapsed: std::cell::Cell::new(std::time::Duration::ZERO),
            sleeps: std::cell::Cell::new(0),
        }
    }
    fn leaked() -> &'static FakeClock {
        Box::leak(Box::new(Self::new()))
    }
}
impl Clock for FakeClock {
    fn now(&self) -> std::time::Instant {
        self.base + self.elapsed.get()
    }
    fn sleep(&self, pause: std::time::Duration) {
        self.elapsed.set(self.elapsed.get() + pause);
        self.sleeps.set(self.sleeps.get() + 1);
    }
}

type Writer = Box<dyn Fn(&Path, &[u8]) -> Result<(), ServiceError>>;

/// Fails (without touching the file) whenever asked to write `fail_on`.
fn failing_write(fail_on: &'static [u8]) -> Writer {
    Box::new(move |path: &Path, bytes: &[u8]| {
        if bytes == fail_on {
            Err(ServiceError::Failed("disk full.".into()))
        } else {
            replace_durably(path, bytes)
        }
    })
}

/// Switches the file to `bytes` and then fails, like a directory flush
/// failing after the rename, whenever asked to write `mutate_on`.
fn mutating_then_failing_write(mutate_on: &'static [u8]) -> Writer {
    Box::new(move |path: &Path, bytes: &[u8]| {
        replace_durably(path, bytes)?;
        if bytes == mutate_on {
            return Err(ServiceError::Failed("flush failed after rename.".into()));
        }
        Ok(())
    })
}

fn calls(manager: &FakeManager) -> Vec<String> {
    manager.calls.borrow().clone()
}

fn out(code: Option<i32>, stdout: &str, stderr: &str) -> QueryOutput {
    QueryOutput {
        code,
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

#[test]
fn launchctl_print_is_absent_only_for_its_own_no_such_service_answer() {
    let label = "dev.bruhs.server";
    // Observed on this machine (read-only queries, nothing installed).
    let absent = out(
        Some(113),
        "",
        "Bad request.\nCould not find service \"dev.bruhs.server\" in domain for user gui: 502\n",
    );
    assert_eq!(parse_launchctl_print(&absent, label), JobState::NotLoaded);
    let no_domain = out(
        Some(112),
        "",
        "Bad request.\nCould not find domain for user gui: 999999\n",
    );
    assert!(matches!(
        parse_launchctl_print(&no_domain, label),
        JobState::Indeterminate(_)
    ));
    assert_eq!(
        parse_launchctl_print(&out(Some(0), "state = running", ""), label),
        JobState::Running
    );
    for unsettled in [
        out(Some(1), "", "Operation not permitted"),
        out(
            Some(113),
            "",
            "Could not find service \"other.label\" in domain",
        ),
        out(Some(5), "", "Input/output error"),
        out(None, "", ""),
    ] {
        assert!(
            matches!(
                parse_launchctl_print(&unsettled, label),
                JobState::Indeterminate(_)
            ),
            "{unsettled:?}"
        );
    }
}

#[test]
fn systemctl_show_needs_every_field_and_a_working_bus() {
    let show = |text: &str| parse_systemctl_show(&out(Some(0), text, ""));
    assert_eq!(
        show("LoadState=not-found\nActiveState=inactive\nMainPID=0\n"),
        JobState::NotLoaded
    );
    assert_eq!(
        show("LoadState=loaded\nActiveState=inactive\nMainPID=0\n"),
        JobState::Inactive
    );
    assert_eq!(
        show("LoadState=loaded\nActiveState=failed\nMainPID=0\n"),
        JobState::Inactive
    );
    assert_eq!(
        show("LoadState=loaded\nActiveState=active\nMainPID=42\n"),
        JobState::Running
    );
    assert_eq!(
        show("LoadState=loaded\nActiveState=deactivating\nMainPID=0\n"),
        JobState::Running
    );
    assert_eq!(
        show("LoadState=loaded\nActiveState=inactive\nMainPID=42\n"),
        JobState::Running
    );
    for unsettled in [
        "LoadState=loaded\nActiveState=inactive\n",
        "LoadState=error\nActiveState=inactive\nMainPID=0\n",
        "LoadState=loaded\nActiveState=inactive\nMainPID=x\n",
        "",
    ] {
        assert!(
            matches!(show(unsettled), JobState::Indeterminate(_)),
            "{unsettled:?}"
        );
    }
    let bus = out(Some(1), "", "Failed to connect to bus: No medium found");
    assert!(matches!(
        parse_systemctl_show(&bus),
        JobState::Indeterminate(_)
    ));
    let denied = out(Some(4), "", "Access denied");
    assert!(matches!(
        parse_systemctl_show(&denied),
        JobState::Indeterminate(_)
    ));
}

#[test]
fn unload_outcomes_never_treat_an_unsettled_state_as_absence() {
    assert!(matches!(
        confirm_unloaded(true, JobState::NotLoaded, ""),
        Ok(Unloaded::Stopped)
    ));
    assert!(matches!(
        confirm_unloaded(false, JobState::NotLoaded, ""),
        Ok(Unloaded::WasAbsent)
    ));
    assert!(matches!(
        confirm_unloaded(true, JobState::Inactive, ""),
        Ok(Unloaded::Stopped)
    ));
    let running = confirm_unloaded(true, JobState::Running, "")
        .unwrap_err()
        .to_string();
    assert!(running.contains("still loaded"), "{running}");
    for unload_ok in [true, false] {
        let unknown = confirm_unloaded(
            unload_ok,
            JobState::Indeterminate("exit 1: denied".into()),
            "",
        )
        .unwrap_err()
        .to_string();
        assert!(
            unknown.contains("Could not confirm") && unknown.contains("denied"),
            "{unknown}"
        );
    }
}

/// Answers launchctl/systemctl calls from a script keyed by the subcommand.
fn scripted(
    answers: Vec<(&'static str, Result<QueryOutput, String>)>,
) -> impl Fn(&str, &[&str]) -> Result<QueryOutput, String> {
    move |_program: &str, args: &[&str]| {
        let verb = args
            .iter()
            .find(|arg| !arg.starts_with("--"))
            .copied()
            .unwrap_or("");
        answers.iter().find(|(name, _)| *name == verb).map_or_else(
            || Err(format!("unscripted {verb}")),
            |(_, answer)| answer.clone(),
        )
    }
}

fn launchd(runner: &Runner) -> Launchd<'_> {
    launchd_with(runner, FakeClock::leaked())
}

fn launchd_with<'a>(runner: &'a Runner, clock: &'a FakeClock) -> Launchd<'a> {
    Launchd {
        domain: "gui/502".into(),
        label: "dev.bruhs.server",
        runner,
        clock,
        settle: SETTLE,
    }
}

#[test]
fn launchd_unload_is_absent_only_when_launchd_says_so() {
    let not_found = out(
        Some(113),
        "",
        "Could not find service \"dev.bruhs.server\" in domain for user gui: 502",
    );
    // bootout fails because nothing is loaded, and print confirms it.
    let runner = scripted(vec![
        (
            "bootout",
            Ok(out(Some(3), "", "Boot-out failed: 3: No such process")),
        ),
        ("print", Ok(not_found.clone())),
    ]);
    assert!(matches!(launchd(&runner).unload(), Ok(Unloaded::WasAbsent)));
    // bootout works and the job is gone.
    let runner = scripted(vec![
        ("bootout", Ok(out(Some(0), "", ""))),
        ("print", Ok(not_found)),
    ]);
    assert!(matches!(launchd(&runner).unload(), Ok(Unloaded::Stopped)));
    // Permission, domain and spawn failures of the check are never absence.
    for check in [
        Ok(out(Some(1), "", "Operation not permitted")),
        Ok(out(
            Some(112),
            "",
            "Could not find domain for user gui: 502",
        )),
        Err("launchctl could not run: No such file or directory".to_owned()),
    ] {
        let runner = scripted(vec![
            (
                "bootout",
                Ok(out(Some(5), "", "Boot-out failed: 5: Input/output error")),
            ),
            ("print", check.clone()),
        ]);
        let error = launchd(&runner).unload().unwrap_err().to_string();
        assert!(error.contains("Could not confirm"), "{check:?}: {error}");
    }
    // Still in the domain after bootout.
    let runner = scripted(vec![
        ("bootout", Ok(out(Some(0), "", ""))),
        ("print", Ok(out(Some(0), "state = running", ""))),
    ]);
    assert!(launchd(&runner)
        .unload()
        .unwrap_err()
        .to_string()
        .contains("still loaded"));
}

#[test]
fn systemd_unload_is_absent_only_when_systemd_says_so() {
    let systemd = |runner: &'static Runner| Systemd {
        unit: "bruhs-server.service",
        runner,
        clock: FakeClock::leaked(),
        settle: SETTLE,
    };
    let leak = |runner: Box<Runner>| -> &'static Runner { Box::leak(runner) };
    let gone = leak(Box::new(scripted(vec![
        (
            "disable",
            Ok(out(
                Some(1),
                "",
                "Unit file bruhs-server.service does not exist.",
            )),
        ),
        (
            "show",
            Ok(out(
                Some(0),
                "LoadState=not-found\nActiveState=inactive\nMainPID=0\n",
                "",
            )),
        ),
    ])));
    assert!(matches!(systemd(gone).unload(), Ok(Unloaded::WasAbsent)));
    let bus = leak(Box::new(scripted(vec![
        ("disable", Ok(out(Some(1), "", "Failed to connect to bus"))),
        (
            "show",
            Ok(out(
                Some(1),
                "",
                "Failed to connect to bus: No medium found",
            )),
        ),
    ])));
    assert!(systemd(bus)
        .unload()
        .unwrap_err()
        .to_string()
        .contains("Could not confirm"));
    let running = leak(Box::new(scripted(vec![
        ("disable", Ok(out(Some(0), "", ""))),
        (
            "show",
            Ok(out(
                Some(0),
                "LoadState=loaded\nActiveState=active\nMainPID=7\n",
                "",
            )),
        ),
    ])));
    assert!(systemd(running)
        .unload()
        .unwrap_err()
        .to_string()
        .contains("still loaded"));
}

#[cfg(unix)]
#[test]
fn an_unreadable_definition_is_an_error_not_an_absent_one() {
    use std::os::unix::fs::PermissionsExt;
    let temp = bruhs_os::temp::tempdir().unwrap();
    assert_eq!(
        read_definition(&temp.path().join("missing.plist")).unwrap(),
        None
    );
    // A directory where the definition should be.
    let dir = temp.path().join("as-dir.plist");
    std::fs::create_dir(&dir).unwrap();
    assert!(read_definition(&dir).is_err());
    // An unreadable file (skipped when running as root, which can read it).
    let locked = temp.path().join("locked.plist");
    std::fs::write(&locked, b"old").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&locked).is_err() {
        assert!(read_definition(&locked).is_err());
        // Restoring around an unreadable definition reports, never assumes.
        let manager = FakeManager::default();
        let error = switch_definition(
            &manager,
            &locked,
            b"new",
            Some(b"old"),
            &failing_write(b"new"),
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("also failed") && error.contains("Could not read"),
            "{error}"
        );
        assert!(calls(&manager).is_empty());
    }
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn a_definition_switch_loads_the_new_definition() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("agents/dev.bruhs.server.plist");
    let manager = FakeManager::default();
    switch_definition(&manager, &path, b"new", None, &replace_durably).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert_eq!(calls(&manager), ["unload", "load new"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
        1
    );
}

#[test]
fn a_write_that_fails_before_switching_keeps_the_old_definition_loaded() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default();
    let error = switch_definition(
        &manager,
        &path,
        b"new",
        Some(b"old"),
        &failing_write(b"new"),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("disk full") && error.contains("restored"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert!(calls(&manager).is_empty(), "nothing unloaded");
}

#[test]
fn a_write_that_switches_then_fails_is_restored_before_any_manager_change() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default();
    let error = switch_definition(
        &manager,
        &path,
        b"new",
        Some(b"old"),
        &mutating_then_failing_write(b"new"),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("flush failed after rename") && error.contains("restored"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert!(calls(&manager).is_empty());
    // With no previous definition, the switched-in file is removed again.
    let fresh = temp.path().join("fresh.plist");
    let error = switch_definition(
        &manager,
        &fresh,
        b"new",
        None,
        &mutating_then_failing_write(b"new"),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("restored"), "{error}");
    assert!(!fresh.exists());
    assert!(calls(&manager).is_empty());
}

#[test]
fn a_mutating_write_whose_restore_also_fails_reports_both() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default();
    // New switches in then fails; restoring old fails without writing.
    let write = |path: &Path, bytes: &[u8]| -> Result<(), ServiceError> {
        if bytes == b"old" {
            return Err(ServiceError::Failed("disk full.".into()));
        }
        replace_durably(path, bytes)?;
        Err(ServiceError::Failed("flush failed after rename.".into()))
    };
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &write)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("flush failed after rename")
            && error.contains("also failed")
            && error.contains("disk full"),
        "{error}"
    );
    assert!(calls(&manager).is_empty());
}

#[test]
fn an_unconfirmed_unload_keeps_the_old_definition_and_loads_nothing() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default().with_unloads(vec![Err("still loaded.")]);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("still loaded") && error.contains("nothing new was loaded"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(calls(&manager), ["unload"]);
}

#[test]
fn an_unconfirmed_unload_whose_restore_fails_reports_both() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default().with_unloads(vec![Err("still loaded.")]);
    let error = switch_definition(
        &manager,
        &path,
        b"new",
        Some(b"old"),
        &failing_write(b"old"),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("still loaded") && error.contains("also failed"),
        "{error}"
    );
    assert_eq!(
        calls(&manager),
        ["unload"],
        "never loads after an unconfirmed unload"
    );
}

#[test]
fn a_failed_load_restores_and_reloads_the_previous_definition() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::failing_loads(1);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("previous service setup was restored"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(
        calls(&manager),
        ["unload", "load new", "unload", "load old"]
    );
}

#[test]
fn a_failed_load_that_cannot_be_confirmed_stopped_is_left_and_reported() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::failing_loads(1)
        .with_unloads(vec![Ok(Unloaded::Stopped), Err("still loaded.")]);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("load refused") && error.contains("nothing was rolled back"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"new", "left as is");
    assert_eq!(calls(&manager), ["unload", "load new", "unload"]);
}

#[test]
fn a_failed_first_install_removes_its_definition() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    let manager = FakeManager::failing_loads(1).with_unloads(vec![Ok(Unloaded::WasAbsent)]);
    assert!(switch_definition(&manager, &path, b"new", None, &replace_durably).is_err());
    assert!(!path.exists());
}

#[test]
fn a_failed_rollback_is_reported_with_the_original_error() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::failing_loads(2);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("load refused") && error.contains("also failed"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    let manager = FakeManager::failing_loads(1);
    let error = switch_definition(
        &manager,
        &path,
        b"new",
        Some(b"old"),
        &failing_write(b"old"),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("also failed") && error.contains("disk full"),
        "{error}"
    );
}

/// Scripted answers per subcommand, in order.
type Script = Vec<(&'static str, Vec<Result<QueryOutput, String>>)>;
/// Calls seen per subcommand.
type Counts = std::rc::Rc<std::cell::RefCell<BTreeMap<String, u32>>>;

/// Answers each subcommand from its own queue; the last answer repeats.
/// Also counts calls per subcommand.
fn sequenced(
    answers: Script,
) -> (
    impl Fn(&str, &[&str]) -> Result<QueryOutput, String>,
    Counts,
) {
    let counts = std::rc::Rc::new(std::cell::RefCell::new(BTreeMap::new()));
    let seen = counts.clone();
    let queues = std::cell::RefCell::new(
        answers
            .into_iter()
            .map(|(verb, list)| (verb, std::collections::VecDeque::from(list)))
            .collect::<Vec<_>>(),
    );
    let runner = move |_program: &str, args: &[&str]| {
        let verb = args
            .iter()
            .find(|arg| !arg.starts_with("--"))
            .copied()
            .unwrap_or("");
        *seen.borrow_mut().entry(verb.to_owned()).or_insert(0) += 1;
        let mut queues = queues.borrow_mut();
        let Some((_, queue)) = queues.iter_mut().find(|(name, _)| *name == verb) else {
            return Err(format!("unscripted {verb}"));
        };
        if queue.len() > 1 {
            queue.pop_front().unwrap()
        } else {
            queue.front().cloned().unwrap()
        }
    };
    (runner, counts)
}

fn running() -> Result<QueryOutput, String> {
    Ok(out(Some(0), "state = running", ""))
}
fn not_found() -> Result<QueryOutput, String> {
    Ok(out(
        Some(113),
        "",
        "Could not find service \"dev.bruhs.server\" in domain for user gui: 502",
    ))
}

#[test]
fn settling_waits_out_teardown_and_never_waits_on_unknown() {
    let clock = FakeClock::new();
    let answers = std::cell::RefCell::new(std::collections::VecDeque::from(vec![
        JobState::Running,
        JobState::Running,
        JobState::NotLoaded,
    ]));
    let query = || answers.borrow_mut().pop_front().unwrap();
    assert_eq!(settle_state(&query, &clock, SETTLE), JobState::NotLoaded);
    assert_eq!(clock.sleeps.get(), 2);
    // Persistent running stops at the deadline, in fake time only.
    let clock = FakeClock::new();
    assert_eq!(
        settle_state(&|| JobState::Running, &clock, SETTLE),
        JobState::Running
    );
    assert!(clock.elapsed.get() >= SETTLE.deadline);
    assert!(clock.elapsed.get() < SETTLE.deadline + SETTLE.interval * 2);
    // Unknown is final at once: no sleep, never absence.
    let clock = FakeClock::new();
    let unknown = || JobState::Indeterminate("exit 1: denied".into());
    assert!(matches!(
        settle_state(&unknown, &clock, SETTLE),
        JobState::Indeterminate(_)
    ));
    assert_eq!(clock.sleeps.get(), 0);
}

#[test]
fn a_job_still_listed_during_teardown_is_confirmed_stopped_once_it_goes() {
    // The R2-lease case: bootout succeeded, print still lists the job briefly.
    let (runner, counts) = sequenced(vec![
        ("bootout", vec![Ok(out(Some(0), "", ""))]),
        ("print", vec![running(), running(), not_found()]),
    ]);
    let clock = FakeClock::new();
    assert!(matches!(
        launchd_with(&runner, &clock).unload(),
        Ok(Unloaded::Stopped)
    ));
    assert_eq!(counts.borrow()["print"], 3);
    assert_eq!(clock.sleeps.get(), 2);
}

#[test]
fn a_job_that_stays_listed_is_still_loaded_at_the_deadline() {
    let (runner, _) = sequenced(vec![
        ("bootout", vec![Ok(out(Some(0), "", ""))]),
        ("print", vec![running()]),
    ]);
    let clock = FakeClock::new();
    let error = launchd_with(&runner, &clock)
        .unload()
        .unwrap_err()
        .to_string();
    assert!(error.contains("still loaded"), "{error}");
    assert!(clock.elapsed.get() >= SETTLE.deadline);
}

#[test]
fn an_unknown_state_during_teardown_fails_at_once_and_keeps_command_detail() {
    // Running, then a permission error: unknown is final, never absence.
    let (runner, counts) = sequenced(vec![
        ("bootout", vec![Ok(out(Some(0), "", ""))]),
        (
            "print",
            vec![running(), Ok(out(Some(1), "", "Operation not permitted"))],
        ),
    ]);
    let clock = FakeClock::new();
    let error = launchd_with(&runner, &clock)
        .unload()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Could not confirm") && error.contains("not permitted"),
        "{error}"
    );
    assert_eq!(counts.borrow()["print"], 2);
    // A refused bootout is queried once, with its detail kept, and never waits.
    let (runner, counts) = sequenced(vec![
        (
            "bootout",
            vec![Ok(out(
                Some(5),
                "",
                "Boot-out failed: 5: Input/output error",
            ))],
        ),
        ("print", vec![running()]),
    ]);
    let clock = FakeClock::new();
    let error = launchd_with(&runner, &clock)
        .unload()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("still loaded") && error.contains("Input/output error"),
        "{error}"
    );
    assert_eq!(counts.borrow()["print"], 1);
    assert_eq!(clock.sleeps.get(), 0);
}

#[test]
fn systemd_waits_for_a_unit_that_is_still_deactivating() {
    let (runner, counts) = sequenced(vec![
        ("disable", vec![Ok(out(Some(0), "", ""))]),
        (
            "show",
            vec![
                Ok(out(
                    Some(0),
                    "LoadState=loaded\nActiveState=deactivating\nMainPID=7\n",
                    "",
                )),
                Ok(out(
                    Some(0),
                    "LoadState=loaded\nActiveState=inactive\nMainPID=0\n",
                    "",
                )),
            ],
        ),
    ]);
    let clock = FakeClock::new();
    let systemd = Systemd {
        unit: "bruhs-server.service",
        runner: &runner,
        clock: &clock,
        settle: SETTLE,
    };
    assert!(matches!(systemd.unload(), Ok(Unloaded::Stopped)));
    assert_eq!(counts.borrow()["show"], 2);
}

#[test]
fn a_reinstall_whose_old_job_stopped_late_reloads_the_restored_definition() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    // Unload is unconfirmed, but after the restore the job is confirmed gone.
    let manager = FakeManager::default()
        .with_unloads(vec![Err("still loaded.")])
        .with_states(vec![JobState::NotLoaded]);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(error.contains("restored and loaded again"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    assert_eq!(calls(&manager), ["unload", "load old"]);
    assert_eq!(manager.queries.get(), 1);
    // Inactive (systemd) confirms the same way.
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default()
        .with_unloads(vec![Err("still loaded.")])
        .with_states(vec![JobState::Inactive]);
    assert!(switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably).is_err());
    assert_eq!(calls(&manager), ["unload", "load old"]);
}

#[test]
fn a_running_or_unknown_old_job_is_never_loaded_twice() {
    for state in [
        JobState::Running,
        JobState::Indeterminate("exit 1: denied".into()),
    ] {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let path = temp.path().join("dev.bruhs.server.plist");
        std::fs::write(&path, b"old").unwrap();
        let manager = FakeManager::default()
            .with_unloads(vec![Err("still loaded.")])
            .with_states(vec![state.clone()]);
        let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("nothing new was loaded"),
            "{state:?}: {error}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(calls(&manager), ["unload"], "{state:?}");
        assert_eq!(manager.queries.get(), 1);
        if let JobState::Indeterminate(why) = &state {
            assert!(error.contains(why), "{error}");
        }
    }
}

#[test]
fn a_failed_reload_after_late_teardown_is_reported_with_both_errors() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::failing_loads(1)
        .with_unloads(vec![Err("still loaded.")])
        .with_states(vec![JobState::NotLoaded]);
    let error = switch_definition(&manager, &path, b"new", Some(b"old"), &replace_durably)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("still loaded")
            && error.contains("loading it again failed")
            && error.contains("load refused"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
}

#[test]
fn recovery_never_queries_or_loads_without_a_restored_previous_definition() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    // First install: there is nothing to reload; the new definition is removed.
    let fresh = temp.path().join("fresh.plist");
    let manager = FakeManager::default()
        .with_unloads(vec![Err("still loaded.")])
        .with_states(vec![JobState::NotLoaded]);
    assert!(switch_definition(&manager, &fresh, b"new", None, &replace_durably).is_err());
    assert!(!fresh.exists());
    assert_eq!(manager.queries.get(), 0);
    assert_eq!(calls(&manager), ["unload"]);
    // A restore that fails: the file is unknown, so nothing is loaded.
    let path = temp.path().join("dev.bruhs.server.plist");
    std::fs::write(&path, b"old").unwrap();
    let manager = FakeManager::default()
        .with_unloads(vec![Err("still loaded.")])
        .with_states(vec![JobState::NotLoaded]);
    let error = switch_definition(
        &manager,
        &path,
        b"new",
        Some(b"old"),
        &failing_write(b"old"),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("also failed"), "{error}");
    assert_eq!(manager.queries.get(), 0);
    assert_eq!(calls(&manager), ["unload"]);
}

#[test]
fn uninstall_confirms_a_late_teardown_before_removing_anything() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let path = temp.path().join("dev.bruhs.server.plist");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let release = stage_release(&held, &home, &binary).unwrap();
    std::fs::write(&path, b"definition").unwrap();
    // Persistent running: everything is kept.
    let (runner, _) = sequenced(vec![
        ("bootout", vec![Ok(out(Some(0), "", ""))]),
        ("print", vec![running()]),
    ]);
    let clock = FakeClock::new();
    let error = uninstall(&held, &launchd_with(&runner, &clock), &home, &path)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("still loaded") && error.contains("kept"),
        "{error}"
    );
    assert!(path.exists() && release.dir.exists());
    // Listed briefly, then gone: confirmed, then removed.
    let (runner, _) = sequenced(vec![
        ("bootout", vec![Ok(out(Some(0), "", ""))]),
        ("print", vec![running(), not_found()]),
    ]);
    let clock = FakeClock::new();
    assert_eq!(
        uninstall(&held, &launchd_with(&runner, &clock), &home, &path).unwrap(),
        Unloaded::Stopped
    );
    assert!(!path.exists() && !release.dir.exists());
}

#[test]
fn uninstall_keeps_the_definition_and_releases_unless_the_stop_is_confirmed() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = temp.path().join("service");
    let path = temp.path().join("dev.bruhs.server.plist");
    let binary = source(temp.path(), b"server v1");
    let held = lock(&home);
    let release = stage_release(&held, &home, &binary).unwrap();
    std::fs::write(&path, b"definition").unwrap();
    let before = tree_bytes(&release.dir);
    // A live service that cannot be confirmed stopped: nothing is removed.
    let manager = FakeManager::default().with_unloads(vec![Err("still loaded.")]);
    let error = uninstall(&held, &manager, &home, &path)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("still loaded") && error.contains("kept"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"definition");
    assert_eq!(tree_bytes(&release.dir), before);
    // Confirmed stopped: the definition and owned releases go.
    let manager = FakeManager::default();
    assert_eq!(
        uninstall(&held, &manager, &home, &path).unwrap(),
        Unloaded::Stopped
    );
    assert!(!path.exists() && !release.dir.exists());
    // Already absent is a confirmed outcome too.
    let manager = FakeManager::default().with_unloads(vec![Ok(Unloaded::WasAbsent)]);
    assert_eq!(
        uninstall(&held, &manager, &home, &path).unwrap(),
        Unloaded::WasAbsent
    );
}

#[test]
fn the_installer_carries_settings_but_not_its_own_lifetime() {
    let env = environment();
    assert!(env.iter().all(|(key, _)| key != "BRUHS_EXIT_WITH_PARENT"));
    assert!(
        env.iter().all(|(key, _)| key != "HOME"),
        "HOME is never set"
    );
}

#[test]
fn the_installer_never_carries_in_memory_secrets() {
    assert!(!carried("BRUHS_SECRET_STORE"));
    assert!(!carried("BRUHS_EXIT_WITH_PARENT"));
    assert!(carried("BRUHS_MEETING_DB"));
    assert!(carried("PATH"));
    assert!(!carried("HOME"));
}

/// D24: a debug build's test upstream never follows the server into
/// the service, which then calls the real apps.
#[test]
fn the_service_never_copies_the_upstream_switch() {
    assert_eq!(bruhs_core::apps::APPS_UPSTREAM_ENV, "BRUHS_APPS_UPSTREAM");
    assert!(!carried(bruhs_core::apps::APPS_UPSTREAM_ENV));
    assert!(carried("BRUHS_APPS_OTHER"));
}
