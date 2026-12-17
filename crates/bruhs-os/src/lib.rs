//! What the native bruhs apps ask the OS about the user: where per-user
//! files go ([`dirs`]), where an executable is ([`which()`]), which
//! languages they prefer ([`locale`]), whether the machine is on battery
//! ([`power`]), and self-removing temporary files and
//! folders ([`temp`]).
//!
//! The optional `state-file` feature provides cross-process version checks
//! and locking for local workspace saves.
//!
//! Directory, language and temporary file helpers replace third-party crates with the same results
//! (`directories`, `which`, `sys-locale`, `tempfile`); `bench/dep-parity` and
//! `bench/native-parity` check them against those crates.

pub mod dirs;
pub mod locale;
pub mod power;
#[cfg(feature = "state-file")]
pub mod state_file;
pub mod temp;
pub mod which;

pub use dirs::{home_dir, BaseDirs, ProjectDirs, UserDirs};
pub use locale::preferred_languages;
pub use which::{which, WhichError};
