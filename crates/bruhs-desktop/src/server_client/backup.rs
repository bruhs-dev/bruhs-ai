//! The backup routes (D20) for Settings, Backup. The desktop saves a
//! backup to a file it chose and opens one from a path on this computer,
//! so the file never travels over HTTP.
//! Making and opening start jobs the page polls with [`ServerClient::backup_job`].
//!
//! A body with a password is written straight into the request and the
//! caller wipes its own copy after the call; the password is never logged,
//! and failure bodies keep only the server's fixed sentence. A native
//! client sends no `Origin`, which the owner-only routes allow.

use super::{ServerClient, ServerError};
use bruhs_models::backup::{
    server_answered, valid_id, valid_stamp, ApplyAccepted, ApplyRestore, BackupJob, BackupOverview,
    CreateBackup, OpenBackup, RestoreStatus, ALL_COPY, GONE, UNREADABLE_REPLY,
};
use bruhs_models::vault::VAULT_UNREACHABLE;
use std::time::Duration;

pub(crate) const BACKUP_PATH: &str = "/api/backup";
pub(crate) const OPEN_PATH: &str = "/api/backup/restore";
pub(crate) const APPLY_PATH: &str = "/api/backup/restore/apply";
pub(crate) const STATUS_PATH: &str = "/api/backup/restore/status";
/// The longest sentence a failure may show; longer bodies are not copy.
const MAX_MESSAGE_LEN: usize = 512;
/// An apply answers only once every bruh run stopped and the background
/// service was asked to stop (ruling F22 a), which can take a while.
const APPLY_TIMEOUT: Duration = Duration::from_secs(120);

/// `/api/backup/jobs/{id}`, or `None` for an id the server would refuse.
pub(crate) fn job_path(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("/api/backup/jobs/{id}"))
}

/// `/api/backup/restore/{id}`: an opened backup.
pub(crate) fn staged_path(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("{OPEN_PATH}/{id}"))
}

/// `/api/backup/pre-restore/{stamp}`: a kept set.
pub(crate) fn kept_path(stamp: &str) -> Option<String> {
    valid_stamp(stamp).then(|| format!("/api/backup/pre-restore/{stamp}"))
}

/// A path for an id the server would refuse is refused here the same way.
fn checked(path: Option<String>) -> Result<String, ServerError> {
    path.ok_or(ServerError::Invalid(GONE))
}

impl ServerError {
    /// The server's own sentence for a refused backup call (`{"error": …}`),
    /// if it sent one that may be shown: any 4xx or 503 sentence, and a
    /// 500's only when it is the backup's fixed copy. Kept sets read it to
    /// tell `NOTHING_TO_PUT_BACK` and `KEYCHAIN_SET_UNREADABLE` apart.
    pub(crate) fn backup_detail(&self) -> Option<String> {
        let Self::Status { code, body, .. } = self else {
            return None;
        };
        let value = serde_json::from_str::<serde_json::Value>(body).ok()?;
        let detail = value.get("error")?.as_str()?.trim();
        let code = code.as_u16();
        let shown = (400..500).contains(&code)
            || code == 503
            || (code == 500 && ALL_COPY.contains(&detail));
        (shown && !detail.is_empty() && detail.len() <= MAX_MESSAGE_LEN).then(|| detail.to_owned())
    }

    /// What the Backup page shows for a failed call: the server's sentence,
    /// else fixed wording for the same failure.
    pub(crate) fn backup_message(&self) -> String {
        if let Some(detail) = self.backup_detail() {
            return detail;
        }
        match self {
            Self::Transport { .. } => VAULT_UNREACHABLE.to_owned(),
            Self::Status { code, .. } => server_answered(code.as_u16()),
            Self::Decode { .. } => UNREADABLE_REPLY.to_owned(),
            Self::Invalid(message) => (*message).to_owned(),
            Self::Client(_) => VAULT_UNREACHABLE.to_owned(),
        }
    }
}

/// A request body that holds a password.
pub(crate) trait PasswordBody {
    fn password_mut(&mut self) -> &mut String;
}

impl PasswordBody for CreateBackup {
    fn password_mut(&mut self) -> &mut String {
        &mut self.password
    }
}

impl PasswordBody for OpenBackup {
    fn password_mut(&mut self) -> &mut String {
        &mut self.password
    }
}

/// A password-holding body that wipes its password when it drops, whether
/// it was sent or its call was dropped before it ran (the app quit).
pub(crate) struct Wiped<T: PasswordBody>(pub(crate) T);

impl<T: PasswordBody> std::ops::Deref for Wiped<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: PasswordBody> Drop for Wiped<T> {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(self.0.password_mut());
    }
}

impl ServerClient {
    async fn backup_delete(&self, path: &str) -> Result<(), ServerError> {
        self.send_empty::<()>(reqwest::Method::DELETE, path, None)
            .await
    }

    /// `GET /api/backup`: sizes, the running job, a waiting or staged
    /// restore and the kept sets. An older server answers 404.
    pub async fn backup_overview(&self) -> Result<BackupOverview, ServerError> {
        self.get_json(BACKUP_PATH).await
    }

    /// `POST /api/backup`: starts making a backup into `destination`. Poll
    /// the job it answers.
    pub async fn create_backup(&self, body: &CreateBackup) -> Result<BackupJob, ServerError> {
        self.send_json(reqwest::Method::POST, BACKUP_PATH, Some(body))
            .await
    }

    /// `GET /api/backup/jobs/{id}`.
    pub async fn backup_job(&self, id: &str) -> Result<BackupJob, ServerError> {
        self.get_json(&checked(job_path(id))?).await
    }

    /// `DELETE /api/backup/jobs/{id}`: stops a running job; its poll then
    /// answers the stop.
    pub async fn cancel_backup_job(&self, id: &str) -> Result<(), ServerError> {
        self.backup_delete(&checked(job_path(id))?).await
    }

    /// `POST /api/backup/restore`: starts opening a backup file. Poll the
    /// job it answers for the preview.
    pub async fn open_backup(&self, body: &OpenBackup) -> Result<BackupJob, ServerError> {
        self.send_json(reqwest::Method::POST, OPEN_PATH, Some(body))
            .await
    }

    /// `DELETE /api/backup/restore/{id}`: drops an opened backup.
    pub async fn discard_staged(&self, id: &str) -> Result<(), ServerError> {
        self.backup_delete(&checked(staged_path(id))?).await
    }

    /// `POST /api/backup/restore/apply`: the confirmed restore. The server
    /// answers, then stops; the desktop then starts again (D17).
    pub async fn apply_restore(&self, body: &ApplyRestore) -> Result<ApplyAccepted, ServerError> {
        self.send_json_with_timeout(reqwest::Method::POST, APPLY_PATH, Some(body), APPLY_TIMEOUT)
            .await
    }

    /// `GET /api/backup/restore/status`: a waiting restore and the last one
    /// applied.
    pub async fn restore_status(&self) -> Result<RestoreStatus, ServerError> {
        self.get_json(STATUS_PATH).await
    }

    /// `DELETE /api/backup/pre-restore/{stamp}`: deletes a kept set.
    pub async fn delete_kept(&self, stamp: &str) -> Result<(), ServerError> {
        self.backup_delete(&checked(kept_path(stamp))?).await
    }
}

#[cfg(test)]
#[path = "backup/tests.rs"]
mod tests;
