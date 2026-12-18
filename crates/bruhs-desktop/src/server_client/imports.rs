//! The import routes (D3, D10) for the Import thread dialog's Export file
//! tab and Move in: the same calls as the web's `api/imports.rs`, except
//! that the desktop names the files or folders its picker chose
//! (`POST /api/import/files`) instead of uploading them. The server reads
//! them in place and never deletes them. Only the server owns
//! `<core>/imports`; the desktop never reads a batch itself.
//!
//! A native client sends no `Origin`, which `/files` requires: it refuses
//! any request that carries one. Every failure becomes the line the dialog
//! shows: the server's fixed copy, else the import's own failure copy.

use super::{ServerClient, ServerError};
use bruhs_models::imports::{
    import_failure_line, valid_batch_id, AgentScan, ImportCallFailure, ImportJob, ImportPaths,
    IMPORT_GONE,
};
use bruhs_models::logic::portable::{ImportSource, ImportedThread};
use bruhs_models::logic::text::url_component;

pub(crate) const FILES_PATH: &str = "/api/import/files";
const UPLOADS_PATH: &str = "/api/import/uploads";

/// `/api/import/uploads/{id}`, for a batch id the server would take.
pub(crate) fn job_path(id: &str) -> Option<String> {
    valid_batch_id(id).then(|| format!("{UPLOADS_PATH}/{id}"))
}

/// One conversation of a read batch.
pub(crate) fn thread_path(source: ImportSource, upload: &str, id: &str) -> Option<String> {
    valid_batch_id(upload).then(|| {
        format!(
            "/api/import/thread?source={}&id={}&upload={upload}",
            source.as_str(),
            url_component(id)
        )
    })
}

/// An agent scan, of `path` when one was given.
pub(crate) fn agents_path(source: ImportSource, path: Option<&str>) -> String {
    let mut route = format!("/api/import/agents?source={}", source.as_str());
    if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
        route.push_str("&path=");
        route.push_str(&url_component(path));
    }
    route
}

/// A batch id the server would refuse is refused here the same way,
/// before any request.
fn checked(path: Option<String>) -> Result<String, ServerError> {
    path.ok_or(ServerError::Invalid(IMPORT_GONE))
}

impl ServerError {
    /// What the Import thread dialog shows for a failed import call: the
    /// same line as the web's (`import_failure_line`).
    pub(crate) fn import_message(&self) -> String {
        let failure = match self {
            Self::Status { code, body, .. } => {
                let detail = serde_json::from_str::<serde_json::Value>(body)
                    .ok()
                    .and_then(|value| value.get("error")?.as_str().map(str::to_owned));
                return import_failure_line(ImportCallFailure::Answered {
                    status: code.as_u16(),
                    detail: detail.as_deref(),
                });
            }
            Self::Transport { .. } | Self::Client(_) => ImportCallFailure::Unreachable,
            Self::Decode { .. } => ImportCallFailure::Unreadable,
            Self::Invalid(message) => return (*message).to_owned(),
        };
        import_failure_line(failure)
    }
}

/// A failed call as the line the dialog shows.
fn shown(error: ServerError) -> String {
    error.import_message()
}

impl ServerClient {
    /// `POST /api/import/files`: starts reading the picked files or folders
    /// in place. Answers 202 with the read; poll it with
    /// [`Self::import_job`].
    pub async fn read_export_files(&self, paths: Vec<String>) -> Result<ImportJob, String> {
        self.send_json(
            reqwest::Method::POST,
            FILES_PATH,
            Some(&ImportPaths { paths }),
        )
        .await
        .map_err(shown)
    }

    /// `GET /api/import/uploads/{id}`: where the read stands.
    pub async fn import_job(&self, id: &str) -> Result<ImportJob, String> {
        let path = checked(job_path(id)).map_err(shown)?;
        self.get_json(&path).await.map_err(shown)
    }

    /// `DELETE /api/import/uploads/{id}`: ends the read, or discards its
    /// batch.
    pub async fn discard_import(&self, id: &str) -> Result<(), String> {
        let path = checked(job_path(id)).map_err(shown)?;
        self.send_empty::<()>(reqwest::Method::DELETE, &path, None)
            .await
            .map_err(shown)
    }

    /// `GET /api/import/thread?source=&id=&upload=`: one conversation of a
    /// read batch, ready to become a thread.
    pub async fn export_thread(
        &self,
        source: ImportSource,
        upload: &str,
        id: &str,
    ) -> Result<ImportedThread, String> {
        let path = checked(thread_path(source, upload, id)).map_err(shown)?;
        self.get_json(&path).await.map_err(shown)
    }

    /// `GET /api/import/agents?source=&path=`: OpenClaw or Hermes Agent
    /// personas, in `path` or the agent's default places.
    pub async fn scan_agents(
        &self,
        source: ImportSource,
        path: Option<&str>,
    ) -> Result<AgentScan, String> {
        self.get_json(&agents_path(source, path))
            .await
            .map_err(shown)
    }
}

#[cfg(test)]
#[path = "imports/tests.rs"]
mod tests;
