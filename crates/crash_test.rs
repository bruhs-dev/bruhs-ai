//! Re-run just the calling test, then kill its child at a durable checkpoint.
//! The parent owns the temporary directory and verifies the recovered state.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ROOT: &str = "BRUHS_CRASH_TEST_ROOT";
const CHECKPOINT: &str = "ready-to-kill";

pub fn child_root() -> Option<PathBuf> {
    std::env::var_os(ROOT).map(PathBuf::from)
}

pub fn checkpoint(root: &Path) -> ! {
    std::fs::write(root.join(CHECKPOINT), []).unwrap();
    // Also bound the child lifetime if the parent itself disappears.
    std::thread::sleep(Duration::from_secs(90));
    panic!("parent did not kill the fixture");
}

pub fn interrupt(root: &Path) {
    let marker = root.join(CHECKPOINT);
    assert!(!marker.exists());
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(std::thread::current().name().unwrap())
        .env(ROOT, root)
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !marker.exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("fixture exited before the checkpoint: {status}");
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("fixture failed to reach its checkpoint");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success());
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&status),
        Some(9)
    );
}
