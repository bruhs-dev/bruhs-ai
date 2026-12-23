use bruhs_models::backup::{
    BackupJob, BackupOptions, BackupOverview, PreRestoreInfo, RestorePreview, RestoreStatus,
};
use peel::SecretText;
use std::path::PathBuf;

pub enum BackupRequest {
    Overview,
    Make {
        destination: PathBuf,
        password: SecretText,
        options: BackupOptions,
        overwrite: bool,
    },
    Open {
        file: PathBuf,
        password: SecretText,
    },
    Job(String),
    Cancel(String),
    Discard(String),
    Replace(Box<RestorePreview>),
    PutBack(PreRestoreInfo),
    Delete(PreRestoreInfo),
}

#[derive(Clone)]
pub enum BackupReply {
    Overview(Box<BackupOverview>, RestoreStatus),
    Job(BackupJob),
    Changed,
    Accepted,
}
pub trait BackupHost: Send + Sync {
    fn call(&self, request: BackupRequest) -> Result<BackupReply, String>;
    fn relaunch(&self) -> Result<(), String>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_backup(mut self, host: impl BackupHost + 'static) -> Self {
        self.owner.backup = Some(std::sync::Arc::new(host));
        self
    }
}
