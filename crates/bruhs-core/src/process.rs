//! Starting helper programs (git, gh, provider CLIs) from the app.
//!
//! On Windows a bare program name only finds `name.exe`: Rust's `Command`
//! appends `.exe` and never reads `PATHEXT`. npm installs CLIs such as
//! `codex`, `grok` and `opencode` as `name.cmd` shims, so `Command::new("codex")`
//! fails with `NotFound` even with Codex on `PATH`. [`background_command`]
//! resolves the name the way `cmd.exe` would, and runs an npm shim's script
//! with `node` directly, without `cmd.exe` and its argument limits.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;

/// How to start a program: `program`, then `args` before the caller's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

impl Launch {
    fn plain(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
        }
    }
}

/// How to start `program`. Elsewhere than Windows this is `program` as given,
/// which the OS looks up on `PATH`.
pub fn resolve_program(program: &OsStr) -> Launch {
    #[cfg(windows)]
    {
        windows_lookup::Lookup::from_env().resolve(program)
    }
    #[cfg(not(windows))]
    {
        Launch::plain(program)
    }
}

/// The first `name` on `path`, as found (not canonicalized). On Windows this
/// also tries each `PATHEXT` extension, then npm's global folder and
/// `%USERPROFILE%\.local\bin`, where an installer that finished after Bruhs
/// started puts CLIs the running app's `PATH` does not list yet.
pub fn find_program(name: &str, path: Option<&OsString>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut lookup = windows_lookup::Lookup::from_env();
        lookup.path = path
            .map(std::env::split_paths)
            .into_iter()
            .flatten()
            .collect();
        lookup.find(std::path::Path::new(name))
    }
    #[cfg(not(windows))]
    {
        std::env::split_paths(path?)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    }
}

/// Configure a background command to run without a Windows console window,
/// with `program` resolved by [`resolve_program`].
pub fn background_command(program: impl AsRef<OsStr>) -> Command {
    let launch = resolve_program(program.as_ref());
    let mut command = Command::new(&launch.program);
    command.args(&launch.args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// [`background_command`] for Tokio.
pub fn background_tokio_command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    tokio::process::Command::from(background_command(program))
}

/// Windows program lookup. Built on every platform under test, so the rules
/// are checked on macOS and Linux too.
#[cfg(any(windows, test))]
mod windows_lookup {
    use super::Launch;
    use std::ffi::OsStr;
    use std::io::Read;
    use std::path::{Path, PathBuf};

    /// npm shims are a few hundred bytes; anything larger is not one.
    const MAX_SHIM_BYTES: u64 = 16 * 1024;

    pub(super) struct Lookup {
        pub(super) path: Vec<PathBuf>,
        pub(super) pathext: Vec<String>,
        /// Searched after `path`.
        pub(super) fallback: Vec<PathBuf>,
    }

    impl Lookup {
        #[cfg(windows)]
        pub(super) fn from_env() -> Self {
            /// What `cmd.exe` uses when `PATHEXT` is unset.
            const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";
            let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
            let pathext = var("PATHEXT")
                .and_then(|value| value.into_string().ok())
                .unwrap_or_else(|| DEFAULT_PATHEXT.into());
            let mut fallback = Vec::new();
            if let Some(appdata) = var("APPDATA") {
                fallback.push(PathBuf::from(appdata).join("npm"));
            }
            if let Some(home) = var("USERPROFILE") {
                fallback.push(PathBuf::from(home).join(".local").join("bin"));
            }
            Self {
                path: var("PATH")
                    .map(|path| std::env::split_paths(&path).collect())
                    .unwrap_or_default(),
                pathext: split_pathext(&pathext),
                fallback,
            }
        }

        pub(super) fn resolve(&self, program: &OsStr) -> Launch {
            let given = Path::new(program);
            let found = if given.is_absolute() || given.components().count() > 1 {
                Some(given.to_path_buf())
            } else {
                self.find(given)
            };
            match found {
                Some(path) => self.launch_for(path),
                None => Launch::plain(program),
            }
        }

        /// The first `name` in a `PATH` folder, then in a fallback folder.
        /// A name without an extension only matches with one of `PATHEXT`'s,
        /// so npm's extensionless `sh` shim beside `name.cmd` is skipped.
        pub(super) fn find(&self, name: &Path) -> Option<PathBuf> {
            let has_extension = name.extension().is_some();
            self.path
                .iter()
                .chain(&self.fallback)
                .filter(|dir| !dir.as_os_str().is_empty())
                .find_map(|dir| {
                    let exact = has_extension
                        .then(|| dir.join(name))
                        .filter(|candidate| candidate.is_file());
                    exact.or_else(|| {
                        self.pathext.iter().find_map(|extension| {
                            // Windows matches either case; npm writes lowercase.
                            [extension.to_ascii_lowercase(), extension.clone()]
                                .into_iter()
                                .find_map(|extension| {
                                    let mut file = name.as_os_str().to_owned();
                                    file.push(extension);
                                    let candidate = dir.join(file);
                                    candidate.is_file().then_some(candidate)
                                })
                        })
                    })
                })
        }

        fn launch_for(&self, path: PathBuf) -> Launch {
            if matches!(extension(&path).as_deref(), Some("cmd" | "bat")) {
                if let Some(launch) = self.npm_shim_launch(&path) {
                    return launch;
                }
            }
            Launch::plain(path)
        }

        /// What an npm `.cmd` shim runs: its target, with `node` for a script.
        fn npm_shim_launch(&self, shim: &Path) -> Option<Launch> {
            let mut text = String::new();
            std::fs::File::open(shim)
                .ok()?
                .take(MAX_SHIM_BYTES)
                .read_to_string(&mut text)
                .ok()?;
            let dir = shim.parent()?;
            let target = npm_shim_target(&text)?
                .split(['\\', '/'])
                .filter(|part| !part.is_empty())
                .fold(dir.to_path_buf(), |path, part| path.join(part));
            if !target.is_file() {
                return None;
            }
            match extension(&target).as_deref() {
                Some("exe" | "com") => Some(Launch::plain(target)),
                Some("js" | "cjs" | "mjs") => {
                    let beside = dir.join("node.exe");
                    let node = if beside.is_file() {
                        beside
                    } else {
                        self.find(Path::new("node"))
                            .filter(|node| extension(node).as_deref() == Some("exe"))?
                    };
                    Some(Launch {
                        program: node,
                        args: vec![target.into_os_string()],
                    })
                }
                _ => None,
            }
        }
    }

    pub(super) fn split_pathext(value: &str) -> Vec<String> {
        value
            .split(';')
            .map(str::trim)
            .filter(|extension| extension.starts_with('.') && extension.len() > 1)
            .map(str::to_owned)
            .collect()
    }

    fn extension(path: &Path) -> Option<String> {
        path.extension()
            .and_then(OsStr::to_str)
            .map(str::to_ascii_lowercase)
    }

    /// The file an npm (`cmd-shim`) `.cmd` runs, relative to the shim's
    /// folder: the last `%dp0%\…` or `%~dp0\…` operand on the line that
    /// passes the arguments on (`%*`). Only shims that run `node` count.
    pub(super) fn npm_shim_target(text: &str) -> Option<&str> {
        if !text.to_ascii_lowercase().contains("node.exe") {
            return None;
        }
        let line = text
            .lines()
            .rev()
            .find(|line| line.trim_end().ends_with("%*"))?;
        line.split('"')
            .skip(1)
            .step_by(2)
            .filter_map(|quoted| {
                quoted
                    .strip_prefix("%dp0%\\")
                    .or_else(|| quoted.strip_prefix("%~dp0\\"))
            })
            .filter(|target| !target.eq_ignore_ascii_case("node.exe"))
            .last()
    }
}

#[cfg(test)]
mod tests;
