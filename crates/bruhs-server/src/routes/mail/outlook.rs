//! Outlook transport shares the canonical cache, not a second mailbox store.
use super::{runtime, AttachmentQuery, MailApiError};
use crate::error::AppError;
use axum::{
    extract::{Path, Query, State},
    http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS},
    response::{IntoResponse, Response},
    Extension, Json,
};
use bruhs_core::{
    mail::{
        outlook::{OutlookClient, OutlookError},
        CacheError, MailError, SyncClient,
    },
    AppState,
};
// The existing sync wire shape is shared; its Gmail name remains source-compatible.
use bruhs_models::{
    connections::ServiceProvider,
    mail::{GmailSyncRequest as SyncRequest, MailSyncResult},
};
use std::sync::Arc;

#[cfg(test)]
mod tests;

pub(super) fn router() -> axum::Router<crate::config::ServerState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/mail/outlook/sync", post(sync))
        .route(
            "/api/mail/outlook/mailboxes/{mailbox}/threads/{external}/attachments/{attachment}",
            get(attachment),
        )
}

async fn sync(
    State(state): State<Arc<AppState>>,
    Extension(client): Extension<Arc<OutlookClient>>,
    body: Result<Json<SyncRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MailSyncResult>, MailApiError> {
    let Json(request) =
        body.map_err(|_| AppError::BadRequest("Invalid Outlook sync request.".into()))?;
    let runtime = runtime(&state)?;
    let result = runtime
        .sync_page(
            state.secrets().connections(),
            SyncClient::Outlook(&client),
            &request,
        )
        .await
        .map_err(MailApiError::Provider)?;
    runtime.touch(&result.mailbox_id);
    Ok(Json(result))
}

async fn attachment(
    State(state): State<Arc<AppState>>,
    Extension(client): Extension<Arc<OutlookClient>>,
    Path((mailbox, external, attachment)): Path<(String, String, String)>,
    query: Result<Query<AttachmentQuery>, axum::extract::rejection::QueryRejection>,
) -> Result<Response, MailApiError> {
    let Query(query) = query.map_err(|_| {
        AppError::BadRequest(
            "Choose the server and Outlook connection that own this attachment.".into(),
        )
    })?;
    let runtime = runtime(&state)?;
    if runtime.host().as_str() != query.host_id {
        return Err(MailError::Cache(CacheError::HostChanged).into());
    }
    let session = runtime
        .session(
            state.secrets().connections(),
            ServiceProvider::Outlook,
            &query.connection_id,
        )
        .await?;
    if session.authorization().mailbox().as_str() != mailbox {
        return Err(AppError::Conflict(
            "Choose the Outlook account that owns this attachment.".into(),
        )
        .into());
    }
    let result = match client.attachment(&session, &external, &attachment).await {
        Ok(result) => result,
        Err(error) => {
            if matches!(error, OutlookError::SignIn) {
                session.mark_needs_sign_in().await;
            }
            return Err(MailApiError::Provider(Arc::new(error.into())));
        }
    };
    drop(session);
    runtime.touch(&mailbox);
    let mut response = (
        [
            (CONTENT_TYPE, "application/octet-stream"),
            (CONTENT_DISPOSITION, "attachment"),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        result.bytes,
    )
        .into_response();
    if let Some(size) = result.item_export_size {
        response.headers_mut().insert(
            "x-bruhs-mail-export-size",
            size.to_string().parse().map_err(|_| {
                AppError::Unavailable("The attachment export size could not be represented.".into())
            })?,
        );
    }
    Ok(response)
}
