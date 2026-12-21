use std::path::Path;
use std::process::{Command, Stdio};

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
#[path = "tests.rs"]
mod tests;
