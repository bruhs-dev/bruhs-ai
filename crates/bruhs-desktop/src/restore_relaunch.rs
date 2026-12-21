//! After a restore is scheduled the desktop starts a new instance of
//! itself and quits (D17): the new one waits for this one's instance lock,
//! then applies the restore before it opens anything. Its quit save lands
//! in the data that becomes the pre-restore set, which is fine.

use std::path::Path;
use std::process::{Command, Stdio};

#[cfg(feature = "gpui")]
use gpui::App;

/// Starts a new instance of this app, detached from this one, then quits:
/// a packaged app through `open -n <bundle>`, a source build by running
/// its own executable in a process group of its own.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests hand Settings, Backup a stand-in")
)]
#[cfg(feature = "gpui")]
pub fn relaunch_and_quit(cx: &mut App) {
    if let Err(error) = start_replacement() {
        tracing::warn!("couldn't start Bruhs again: {error}");
    }
    cx.quit();
}

pub(crate) fn start_replacement() -> std::io::Result<()> {
    let bundle = bruhs_core::updates::release::current_app_bundle();
    let exe = std::env::current_exe().ok();
    relaunch_command(bundle.as_deref(), exe.as_deref())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

fn relaunch_command(bundle: Option<&Path>, exe: Option<&Path>) -> Command {
    match (bundle, exe) {
        (Some(bundle), _) => {
            let mut command = Command::new("/usr/bin/open");
            command.arg("-n").arg(bundle);
            command
        }
        (None, exe) => {
            #[cfg_attr(
                not(unix),
                expect(unused_mut, reason = "only unix starts it in a group of its own")
            )]
            let mut command = Command::new(exe.unwrap_or_else(|| Path::new("bruhs-desktop")));
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            command
        }
    }
}

#[cfg(test)]
mod tests;
