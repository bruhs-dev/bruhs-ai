//! Where the desktop app keeps its files.
//!
//! Everything lives under one per-user data directory: on macOS
//! `~/Library/Application Support/bruhs-ai` (where earlier versions already
//! wrote, so existing state keeps loading), on Linux
//! `$XDG_DATA_HOME/bruhs-ai` (usually `~/.local/share/bruhs-ai`), on Windows
//! `%APPDATA%\bruhs-ai`.

use std::path::PathBuf;

const APP_DIR: &str = "bruhs-ai";
const ATTACHMENTS_DIR: &str = "knowledge-attachments";
const LOGS_DIR: &str = "logs";

/// The platform's per-user data directory for bruhs-ai.
pub fn app_data_dir() -> Option<PathBuf> {
    bruhs_os::BaseDirs::new().map(|dirs| dirs.data_dir().join(APP_DIR))
}

/// The desktop's saved workspace state.
pub fn desktop_state_file() -> Option<PathBuf> {
    bruhs_core::delivery::writer::desktop_state_file()
}

/// Where knowledge attachment payloads are copied (beside the state file).
pub fn knowledge_attachments_dir() -> Option<PathBuf> {
    desktop_state_file().and_then(|state| state.parent().map(|parent| parent.join(ATTACHMENTS_DIR)))
}

/// The desktop's log files.
pub fn log_dir() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join(LOGS_DIR))
}

#[cfg(test)]
mod tests;
