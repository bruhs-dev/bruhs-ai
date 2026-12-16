//! UI mail reads use the canonical host cache; provider sync retains broker access.
use crate::error::AppError;
use axum::{
    extract::{Path, Query, State},
    http::{
        header::{CONTENT_DISPOSITION, CONTENT_TYPE, RETRY_AFTER, X_CONTENT_TYPE_OPTIONS},
        StatusCode,
    },
    response::{IntoResponse, Response},
    Extension, Json,
};
use bruhs_core::{
    mail::{
        gmail::{GmailClient, GmailError},
        outlook::OutlookError,
        CacheError, MailError, MailRuntime, SyncClient, SyncError,
    },
    AppState,
};
use bruhs_models::{connections::ServiceProvider, mail::*};
use serde::Deserialize;
use std::sync::Arc;

mod compose;
mod events;
mod outlook;
mod schedule;
pub(crate) use schedule::auto_sync_enabled;
#[cfg(test)]
mod tests;

pub fn router() -> axum::Router<crate::config::ServerState> {
    use axum::routing::{delete, get, post};
    axum::Router::new()
        .merge(compose::router())
        .merge(events::router())
        .merge(outlook::router())
        .merge(schedule::router())
        .route("/api/mail", get(mailboxes))
        .route("/api/mail/mailboxes/{mailbox}", delete(delete_mailbox))
        .route("/api/mail/mailboxes/{mailbox}/threads", get(browse))
        .route(
            "/api/mail/mailboxes/{mailbox}/threads/{external}",
            get(thread),
        )
        .route("/api/mail/gmail/sync", post(sync_gmail))
        .route(
            "/api/mail/mailboxes/{mailbox}/threads/{external}/attachments/{attachment}",
            get(attachment),
        )
}

fn runtime(state: &AppState) -> Result<&MailRuntime, AppError> {
    state.mail().ok_or_else(|| {
        AppError::Unavailable(
            "Mail storage is unavailable on this server. Restart it and retry.".into(),
        )
    })
}

fn error(error: MailError) -> AppError {
    mail_error(&error)
}

fn mail_error(error: &MailError) -> AppError {
    let message = error.to_string();
    match error {
        MailError::Cache(CacheError::UnknownMailbox) => AppError::NotFound(message),
        MailError::Cache(CacheError::HostChanged | CacheError::RevisionConflict) => {
            AppError::Conflict(message)
        }
        MailError::Cache(
            CacheError::Storage(_) | CacheError::UnsupportedSchema | CacheError::CorruptRecord,
        )
        | MailError::Storage
        | MailError::Worker
        | MailError::AlreadyOwned => AppError::Unavailable(message),
        MailError::Authorization(_) => AppError::Forbidden(message),
        _ => AppError::BadRequest(message),
    }
}

pub async fn mailboxes(
    State(state): State<Arc<AppState>>,
) -> Result<Json<MailboxesSnapshot>, AppError> {
    runtime(&state)?.mailboxes().await.map(Json).map_err(error)
}

pub async fn delete_mailbox(
    State(state): State<Arc<AppState>>,
    Path(mailbox): Path<String>,
    query: Result<Query<HostQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<StatusCode, AppError> {
    let Query(query) = query.map_err(|_| {
        AppError::BadRequest("Choose the mail server that owns this mailbox.".into())
    })?;
    let runtime = runtime(&state)?;
    if query.host_id != runtime.host().as_str() {
        return Err(error(MailError::Cache(CacheError::HostChanged)));
    }
    let snapshot = runtime.mailboxes().await.map_err(error)?;
    let Some(summary) = snapshot
        .mailboxes
        .iter()
        .find(|row| row.mailbox_id == mailbox)
    else {
        return Err(error(MailError::Cache(CacheError::UnknownMailbox)));
    };
    let connection = state
        .secrets()
        .connections()
        .connection_for_mailbox(summary.provider, &mailbox)
        .await
        .map_err(|e| AppError::Unavailable(e.to_string()))?;
    if connection.id.is_some() {
        return Err(AppError::Conflict(
            "Disconnect this account before removing its saved mail.".into(),
        ));
    }
    runtime
        .delete_mailbox(query.host_id, mailbox)
        .await
        .map_err(error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn browse(
    State(state): State<Arc<AppState>>,
    Path(mailbox): Path<String>,
    query: Result<Query<MailBrowseQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<MailThreadsPage>, AppError> {
    let Query(query) = query.map_err(|_| AppError::BadRequest("Invalid mailbox query.".into()))?;
    let runtime = runtime(&state)?;
    let page = runtime
        .browse(mailbox.clone(), query)
        .await
        .map_err(error)?;
    runtime.touch(&mailbox);
    Ok(Json(page))
}

#[derive(Deserialize)]
pub struct HostQuery {
    host_id: String,
}

#[derive(Deserialize)]
pub struct AttachmentQuery {
    host_id: String,
    connection_id: String,
}

pub async fn attachment(
    State(state): State<Arc<AppState>>,
    Extension(client): Extension<Arc<GmailClient>>,
    Path((mailbox, external, attachment)): Path<(String, String, String)>,
    query: Result<Query<AttachmentQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Response, MailApiError> {
    let Query(query) = query.map_err(|_| {
        AppError::BadRequest(
            "Choose the server and Gmail connection that own this attachment.".into(),
        )
    })?;
    let runtime = runtime(&state)?;
    if runtime.host().as_str() != query.host_id {
        return Err(MailError::Cache(CacheError::HostChanged).into());
    }
    let session = runtime
        .session(
            state.secrets().connections(),
            ServiceProvider::Gmail,
            &query.connection_id,
        )
        .await?;
    if session.authorization().mailbox().as_str() != mailbox {
        return Err(AppError::Conflict(
            "Choose the Gmail account that owns this attachment.".into(),
        )
        .into());
    }
    let attachment = match client.attachment(&session, &external, &attachment).await {
        Ok(attachment) => attachment,
        Err(error) => {
            if matches!(error, GmailError::SignIn) {
                session.mark_needs_sign_in().await;
            }
            return Err(MailApiError::Provider(Arc::new(error.into())));
        }
    };
    drop(session);
    runtime.touch(&mailbox);
    // No MIME or filename supplied by an email can turn this response into an
    // inline document or inject headers. Clients use the saved metadata to name
    // an explicitly downloaded file, after their own destination review.
    Ok((
        [
            (CONTENT_TYPE, "application/octet-stream"),
            (CONTENT_DISPOSITION, "attachment"),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        attachment.bytes,
    )
        .into_response())
}

pub async fn thread(
    State(state): State<Arc<AppState>>,
    Path((mailbox, external)): Path<(String, String)>,
    query: Result<Query<HostQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<ConnectedMailThread>, AppError> {
    let Query(query) = query.map_err(|_| {
        AppError::BadRequest("Choose the mail server that owns this thread.".into())
    })?;
    let runtime = runtime(&state)?;
    let thread = runtime
        .connected_thread(query.host_id, mailbox.clone(), external)
        .await
        .map_err(error)?
        .ok_or_else(|| {
            AppError::NotFound(
                "This cached mail thread is not available. Refresh the mailbox.".into(),
            )
        })?;
    runtime.touch(&mailbox);
    Ok(Json(thread))
}

pub enum MailApiError {
    App(AppError),
    Provider(Arc<SyncError>),
}
impl From<AppError> for MailApiError {
    fn from(error: AppError) -> Self {
        Self::App(error)
    }
}
impl From<MailError> for MailApiError {
    fn from(value: MailError) -> Self {
        Self::App(error(value))
    }
}

impl IntoResponse for MailApiError {
    fn into_response(self) -> Response {
        let provider = match self {
            Self::App(error) => return error.into_response(),
            Self::Provider(error) => error,
        };
        let message = provider.to_string();
        match provider.as_ref() {
            SyncError::Gmail(GmailError::RateLimited {
                retry_after_seconds,
            })
            | SyncError::Outlook(OutlookError::RateLimited {
                retry_after_seconds,
            }) => {
                let mut response = (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(serde_json::json!({"error":message,"retry_after_seconds":retry_after_seconds})),
                ).into_response();
                if let Some(seconds) = retry_after_seconds {
                    if let Ok(value) = seconds.to_string().parse() {
                        response.headers_mut().insert(RETRY_AFTER, value);
                    }
                }
                response
            }
            SyncError::Mail(cause)
            | SyncError::Gmail(GmailError::Mail(cause))
            | SyncError::Outlook(OutlookError::Mail(cause)) => mail_error(cause).into_response(),
            SyncError::Gmail(
                GmailError::SignIn | GmailError::Permission | GmailError::DomainPolicy,
            )
            | SyncError::Outlook(
                OutlookError::SignIn | OutlookError::Permission | OutlookError::UnsupportedAccount,
            ) => AppError::Forbidden(message).into_response(),
            SyncError::Gmail(GmailError::NotFound) | SyncError::Outlook(OutlookError::NotFound) => {
                AppError::NotFound(message).into_response()
            }
            SyncError::WrongMailbox(_)
            | SyncError::Gmail(GmailError::InvalidCheckpoint)
            | SyncError::Outlook(OutlookError::InvalidCheckpoint | OutlookError::SyncExpired) => {
                AppError::Conflict(message).into_response()
            }
            SyncError::Gmail(
                GmailError::WrongProvider | GmailError::TooLarge | GmailError::UnsupportedEncoding,
            )
            | SyncError::Outlook(
                OutlookError::WrongProvider
                | OutlookError::TooLarge
                | OutlookError::UnsupportedAttachment,
            ) => AppError::BadRequest(message).into_response(),
            _ => AppError::Unavailable(message).into_response(),
        }
    }
}

pub async fn sync_gmail(
    State(state): State<Arc<AppState>>,
    Extension(client): Extension<Arc<GmailClient>>,
    body: Result<Json<GmailSyncRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MailSyncResult>, MailApiError> {
    let Json(request) =
        body.map_err(|_| AppError::BadRequest("Invalid Gmail sync request.".into()))?;
    let runtime = runtime(&state)?;
    let result = runtime
        .sync_page(
            state.secrets().connections(),
            SyncClient::Gmail(&client),
            &request,
        )
        .await
        .map_err(MailApiError::Provider)?;
    runtime.touch(&result.mailbox_id);
    Ok(Json(result))
}
