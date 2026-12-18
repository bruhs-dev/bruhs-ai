//! UI-only account connection controls. Responses never contain OAuth tokens.
use crate::error::AppError;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use bruhs_core::{connections::ConnectionError, AppState};
use bruhs_models::connections::*;
use std::sync::Arc;

fn error(error: ConnectionError) -> AppError {
    match error {
        ConnectionError::Cancelled => AppError::NotFound(error.to_string()),
        ConnectionError::Storage | ConnectionError::Network => {
            AppError::Unavailable(error.to_string())
        }
        _ => AppError::BadRequest(error.to_string()),
    }
}

/// Every saved account of every provider, and an empty row for a provider
/// with none. Gmail and Outlook can list several accounts.
pub async fn list(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ServiceConnection>>, AppError> {
    state
        .secrets()
        .connections()
        .list()
        .await
        .map(Json)
        .map_err(error)
}

#[derive(serde::Deserialize)]
pub struct ConnectionQuery {
    /// The cached mailbox whose account to return.
    mailbox_id: Option<String>,
}

/// The provider's first connected account, or with `?mailbox_id=` the
/// account that reads that mailbox (an empty row when none does).
pub async fn get(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<ServiceProvider>,
    Query(query): Query<ConnectionQuery>,
) -> Result<Json<ServiceConnection>, AppError> {
    let connections = state.secrets().connections();
    match query.mailbox_id.as_deref() {
        Some(mailbox) => connections.connection_for_mailbox(provider, mailbox).await,
        None => connections.connection(provider).await,
    }
    .map(Json)
    .map_err(error)
}

#[cfg(test)]
mod tests;
