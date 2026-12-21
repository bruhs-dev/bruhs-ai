//! After a restore is scheduled the desktop starts a new instance of
//! itself and quits (D17): the new one waits for this one's instance lock,
//! then applies the restore before it opens anything. Its quit save lands
//! in the data that becomes the pre-restore set, which is fine.

mod process;

use gpui::App;

/// Starts a new instance of this app, detached from this one, then quits:
/// a packaged app through `open -n <bundle>`, a source build by running
/// its own executable in a process group of its own.
#[cfg_attr(
    test,
    expect(dead_code, reason = "tests hand Settings, Backup a stand-in")
)]
pub fn relaunch_and_quit(cx: &mut App) {
    if let Err(error) = process::start_replacement() {
        tracing::warn!("couldn't start Bruhs again: {error}");
    }
    cx.quit();
}
