use super::*;
use std::cell::{Cell, RefCell};

/// A job that answers as told and counts what it was asked.
struct FakeJob {
    loaded: Result<Option<Option<u32>>, ()>,
    stops: Cell<u32>,
    starts: Cell<u32>,
}

impl FakeJob {
    fn new(loaded: Result<Option<Option<u32>>, ()>) -> Self {
        Self {
            loaded,
            stops: Cell::new(0),
            starts: Cell::new(0),
        }
    }
}

impl Job for FakeJob {
    fn process(&self) -> Result<Option<Option<u32>>, ServiceError> {
        self.loaded
            .map_err(|()| ServiceError::Failed("unknown".into()))
    }
    fn stop(&self, _pid: Option<u32>) -> Result<(), ServiceError> {
        self.stops.set(self.stops.get() + 1);
        Ok(())
    }
    fn start(&self) -> Result<(), ServiceError> {
        self.starts.set(self.starts.get() + 1);
        Ok(())
    }
}

#[test]
fn stopping_for_a_restore_stops_only_a_loaded_service() {
    let own = Some(7);
    // Installed and running: stopped once.
    let job = FakeJob::new(Ok(Some(Some(42))));
    assert!(stop_job(true, &job, own).unwrap());
    assert_eq!(job.stops.get(), 1);
    // Loaded with no process: still asked to stop, and restarted after.
    // systemd's stop cancels a restart it queued; launchd has nothing
    // to signal (see `a_restore_keeps_the_launchd_job_loaded`).
    let job = FakeJob::new(Ok(Some(None)));
    assert!(stop_job(true, &job, own).unwrap());
    assert_eq!(job.stops.get(), 1);
    // Not installed under this home: nothing asked, nothing to restart.
    let job = FakeJob::new(Ok(Some(Some(42))));
    assert!(!stop_job(false, &job, own).unwrap());
    assert_eq!(job.stops.get(), 0);
    // Installed but not loaded.
    let job = FakeJob::new(Ok(None));
    assert!(!stop_job(true, &job, own).unwrap());
    assert_eq!(job.stops.get(), 0);
    // This process is the service: it stops by exiting, never by a
    // signal from itself.
    let job = FakeJob::new(Ok(Some(Some(7))));
    assert!(stop_job(true, &job, own).unwrap());
    assert_eq!(job.stops.get(), 0);
    // A state that can't be read is an error, never "not running".
    let job = FakeJob::new(Err(()));
    assert!(stop_job(true, &job, own).is_err());
    assert_eq!(job.stops.get(), 0);
}

#[test]
fn starting_after_a_restore_starts_the_installed_job() {
    let job = FakeJob::new(Ok(None));
    start_job(true, &job).unwrap();
    assert_eq!(job.starts.get(), 1);
    let job = FakeJob::new(Ok(None));
    start_job(false, &job).unwrap();
    assert_eq!(job.starts.get(), 0);
}

/// A clock that moves only when asked to sleep.
struct StepClock {
    base: std::time::Instant,
    elapsed: Cell<std::time::Duration>,
}
impl Clock for StepClock {
    fn now(&self) -> std::time::Instant {
        self.base + self.elapsed.get()
    }
    fn sleep(&self, pause: std::time::Duration) {
        self.elapsed.set(self.elapsed.get() + pause);
    }
}
fn clock() -> StepClock {
    StepClock {
        base: std::time::Instant::now(),
        elapsed: Cell::new(std::time::Duration::ZERO),
    }
}

fn output(code: i32, stdout: &str, stderr: &str) -> QueryOutput {
    QueryOutput {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

#[test]
fn a_restore_keeps_the_launchd_job_loaded() {
    let calls: &'static RefCell<Vec<String>> = Box::leak(Box::default());
    let killed: &'static Cell<bool> = Box::leak(Box::default());
    let runner = move |program: &str, args: &[&str]| {
        calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        match args.first().copied() {
            Some("print") if killed.get() => Ok(output(0, "state = not running\n", "")),
            Some("print") => Ok(output(0, "state = running\n\tpid = 4242\n", "")),
            Some("kill") => {
                killed.set(true);
                Ok(output(0, "", ""))
            }
            Some("kickstart") => Ok(output(0, "", "")),
            _ => Ok(output(5, "", "unexpected")),
        }
    };
    let clock = clock();
    let job = Launchd {
        domain: "gui/502".into(),
        label: "dev.bruhs.server",
        runner: &runner,
        clock: &clock,
        settle: STOP_SETTLE,
    };
    assert_eq!(job.process().unwrap(), Some(Some(4242)));
    job.stop(Some(4242)).unwrap();
    assert_eq!(job.process().unwrap(), Some(None));
    job.start().unwrap();
    let calls = calls.borrow().clone();
    assert!(calls.contains(&"launchctl kill SIGTERM gui/502/dev.bruhs.server".to_owned()));
    assert!(calls.contains(&"launchctl kickstart gui/502/dev.bruhs.server".to_owned()));
    assert!(
        !calls
            .iter()
            .any(|call| call.contains("bootout") || call.contains("bootstrap")),
        "{calls:?}"
    );
    // A loaded job with no process has nothing to signal, and nothing
    // is asked of launchd: a start it makes meanwhile meets the start
    // check, which waits for the restore (final review C-M5).
    let asked: &'static Cell<u32> = Box::leak(Box::default());
    let quiet = |_: &str, args: &[&str]| {
        asked.set(asked.get() + 1);
        match args.first().copied() {
            Some("kill") => Ok(output(3, "", "No such process")),
            _ => Ok(output(0, "state = not running\n", "")),
        }
    };
    let job = Launchd {
        domain: "gui/502".into(),
        label: "dev.bruhs.server",
        runner: &quiet,
        clock: &clock,
        settle: STOP_SETTLE,
    };
    job.stop(None).unwrap();
    assert_eq!(asked.get(), 0);
    // A process that never leaves is an error, not a stop.
    let stuck = |_: &str, args: &[&str]| match args.first().copied() {
        Some("print") => Ok(output(0, "\tpid = 4242\n", "")),
        _ => Ok(output(0, "", "")),
    };
    let job = Launchd {
        domain: "gui/502".into(),
        label: "dev.bruhs.server",
        runner: &stuck,
        clock: &clock,
        settle: STOP_SETTLE,
    };
    assert!(job.stop(Some(4242)).is_err());
}

#[test]
fn a_restore_keeps_the_systemd_unit_enabled() {
    let calls: &'static RefCell<Vec<String>> = Box::leak(Box::default());
    let stopped: &'static Cell<bool> = Box::leak(Box::default());
    let runner = move |program: &str, args: &[&str]| {
        calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        match args.get(1).copied() {
            Some("show") if stopped.get() => Ok(output(
                0,
                "LoadState=loaded\nActiveState=inactive\nMainPID=0\n",
                "",
            )),
            Some("show") => Ok(output(
                0,
                "LoadState=loaded\nActiveState=active\nMainPID=4242\n",
                "",
            )),
            Some("stop") => {
                stopped.set(true);
                Ok(output(0, "", ""))
            }
            Some("start") => Ok(output(0, "", "")),
            _ => Ok(output(5, "", "unexpected")),
        }
    };
    let clock = clock();
    let job = Systemd {
        unit: "bruhs-server.service",
        runner: &runner,
        clock: &clock,
        settle: STOP_SETTLE,
    };
    assert_eq!(job.process().unwrap(), Some(Some(4242)));
    job.stop(Some(4242)).unwrap();
    assert_eq!(job.process().unwrap(), None);
    job.start().unwrap();
    let calls = calls.borrow().clone();
    assert!(calls.contains(&"systemctl --user stop bruhs-server.service".to_owned()));
    assert!(calls.contains(&"systemctl --user start bruhs-server.service".to_owned()));
    assert!(
        !calls
            .iter()
            .any(|call| call.contains("disable") || call.contains("enable")),
        "{calls:?}"
    );
}
