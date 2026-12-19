//! Stopping the background service for a restore and starting it again
//! after (D15, D16, ruling F22), in a way the detached applier survives.
//!
//! The job stays loaded throughout. On macOS a restore sends the service's
//! process SIGTERM: it shuts down cleanly and exits 0, which
//! `KeepAlive.SuccessfulExit=false` doesn't restart, and the applier starts
//! it again with `launchctl kickstart` (`bootstrap` refuses a job that is
//! still loaded). On Linux it is `systemctl --user stop` and `start`, never
//! `disable --now`. Nothing here runs unless the service's definition
//! exists under this process's `HOME`, so a scratch home never stops the
//! owner's real service (the gui domain is per user, not per home).

use super::{
    definition_path, gui_domain, launchd_pid, parse_launchctl_print, parse_systemctl_show, ran,
    real_runner, Asker, Clock, JobState, Launchd, QueryOutput, ServiceError, Settle, Systemd,
    LABEL, REAL_CLOCK, UNIT,
};

/// How long a stopping service gets to shut down: its own grace for open
/// connections, and closing the bruhs' browsers.
const STOP_SETTLE: Settle = Settle {
    deadline: std::time::Duration::from_secs(30),
    interval: std::time::Duration::from_millis(200),
};

/// The service's job as a restore sees it; launchd or systemd in use, a
/// fake in tests.
pub(crate) trait Job {
    /// `None` when the job isn't loaded (or, under systemd, not active);
    /// otherwise its process, if it has one. A state that can't be read is
    /// an error.
    fn process(&self) -> Result<Option<Option<u32>>, ServiceError>;
    /// Stops the job's process, `pid` when it has one, and confirms it is
    /// gone. The job stays loaded.
    fn stop(&self, pid: Option<u32>) -> Result<(), ServiceError>;
    /// Starts the loaded job again.
    fn start(&self) -> Result<(), ServiceError>;
}

/// Stops the installed service before a restore. `Ok(true)` when it was
/// loaded, so the applier starts it again after; `Ok(false)` when it isn't
/// installed under this `HOME` or isn't loaded. When `asker` is the
/// service's own process, nothing is signalled: that process stops by
/// shutting down after it answers (ruling F22 a).
pub(crate) fn stop_for_restore(asker: Asker) -> Result<bool, ServiceError> {
    let installed = definition_path()?.is_file();
    if !installed {
        return Ok(false);
    }
    let own = match asker {
        Asker::Server { pid } => Some(pid),
        Asker::Cli { .. } => None,
    };
    stop_job(installed, real_job()?.as_ref(), own)
}

/// Starts the installed service again after a restore, keeping its
/// definition as it is. Does nothing unless it is installed under this
/// `HOME`.
pub(crate) fn start_after_restore() -> Result<(), ServiceError> {
    let installed = definition_path()?.is_file();
    if !installed {
        return Ok(());
    }
    start_job(installed, real_job()?.as_ref())
}

fn stop_job(installed: bool, job: &dyn Job, own: Option<u32>) -> Result<bool, ServiceError> {
    if !installed {
        return Ok(false);
    }
    match job.process()? {
        None => Ok(false),
        Some(Some(pid)) if Some(pid) == own => Ok(true),
        Some(pid) => job.stop(pid).map(|()| true),
    }
}

fn start_job(installed: bool, job: &dyn Job) -> Result<(), ServiceError> {
    if installed {
        job.start()
    } else {
        Ok(())
    }
}

fn real_job() -> Result<Box<dyn Job>, ServiceError> {
    if cfg!(target_os = "macos") {
        Ok(Box::new(Launchd {
            domain: gui_domain()?,
            label: LABEL,
            runner: &real_runner,
            clock: &REAL_CLOCK,
            settle: STOP_SETTLE,
        }))
    } else if cfg!(target_os = "linux") {
        Ok(Box::new(Systemd {
            unit: UNIT,
            runner: &real_runner,
            clock: &REAL_CLOCK,
            settle: STOP_SETTLE,
        }))
    } else {
        Err(ServiceError::Unsupported(
            "Background service restores support macOS and Linux.".into(),
        ))
    }
}

/// Asks `process` until the job has no process, or fails at the deadline.
fn wait_gone(job: &dyn Job, clock: &dyn Clock, settle: Settle) -> Result<(), ServiceError> {
    let started = clock.now();
    loop {
        if !matches!(job.process()?, Some(Some(_))) {
            return Ok(());
        }
        if clock.now().saturating_duration_since(started) >= settle.deadline {
            return Err(ServiceError::Failed(
                "The background service is still running after the request to stop it.".into(),
            ));
        }
        clock.sleep(settle.interval);
    }
}

fn read_state(
    output: Result<QueryOutput, String>,
    parse: impl Fn(&QueryOutput) -> JobState,
    pid: impl Fn(&QueryOutput) -> Option<u32>,
) -> Result<Option<Option<u32>>, ServiceError> {
    let output = output.map_err(ServiceError::Failed)?;
    match parse(&output) {
        JobState::Running => Ok(Some(pid(&output))),
        JobState::NotLoaded | JobState::Inactive => Ok(None),
        JobState::Indeterminate(why) => Err(ServiceError::Failed(format!(
            "Could not read the background service's state ({why})."
        ))),
    }
}

impl Job for Launchd<'_> {
    fn process(&self) -> Result<Option<Option<u32>>, ServiceError> {
        let target = format!("{}/{}", self.domain, self.label);
        read_state(
            (self.runner)("launchctl", &["print", &target]),
            |output| parse_launchctl_print(output, self.label),
            |output| launchd_pid(&output.stdout),
        )
    }

    /// Signals the job's process. A loaded job with none has nothing to
    /// stop, and launchd may still start it during the restore (its
    /// `KeepAlive`, after a throttle): that start meets the start check,
    /// which waits for the restore before opening anything (ruling F20 b,
    /// final review C-M5).
    fn stop(&self, pid: Option<u32>) -> Result<(), ServiceError> {
        if pid.is_none() {
            return Ok(());
        }
        let target = format!("{}/{}", self.domain, self.label);
        ran((self.runner)("launchctl", &["kill", "SIGTERM", &target]))?;
        wait_gone(self, self.clock, self.settle)
    }

    fn start(&self) -> Result<(), ServiceError> {
        let target = format!("{}/{}", self.domain, self.label);
        ran((self.runner)("launchctl", &["kickstart", &target])).map(drop)
    }
}

impl Job for Systemd<'_> {
    fn process(&self) -> Result<Option<Option<u32>>, ServiceError> {
        read_state(
            (self.runner)(
                "systemctl",
                &[
                    "--user",
                    "show",
                    self.unit,
                    "--property=LoadState,ActiveState,MainPID",
                ],
            ),
            parse_systemctl_show,
            |output| {
                output
                    .stdout
                    .lines()
                    .find_map(|line| line.strip_prefix("MainPID="))
                    .and_then(|pid| pid.trim().parse::<u32>().ok())
                    .filter(|pid| *pid != 0)
            },
        )
    }

    /// `stop` also cancels a restart systemd has queued, so the job stays
    /// down while the restore runs.
    fn stop(&self, _pid: Option<u32>) -> Result<(), ServiceError> {
        ran((self.runner)("systemctl", &["--user", "stop", self.unit]))?;
        wait_gone(self, self.clock, self.settle)
    }

    fn start(&self) -> Result<(), ServiceError> {
        ran((self.runner)("systemctl", &["--user", "start", self.unit])).map(drop)
    }
}

#[cfg(test)]
mod tests;
