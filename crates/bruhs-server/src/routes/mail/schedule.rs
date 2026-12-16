//! Automatic mail checks: the stored setting and the scheduler's status.

use super::{error, runtime};
use crate::error::AppError;
use axum::{
    extract::{Path, State},
    Json,
};
use bruhs_core::{
    mail::{gmail::GmailError, outlook::OutlookError, MailRuntime},
    AppState,
};
use bruhs_models::{
    connections::{ConnectionState, ServiceProvider},
    mail::*,
};
use std::{sync::Arc, time::Duration};

/// A mailbox used within this long counts as active.
const ACTIVE_WINDOW: Duration = Duration::from_secs(10 * 60);

pub(super) fn router() -> axum::Router<crate::config::ServerState> {
    use axum::routing::{get, put};
    axum::Router::new()
        .route("/api/mail/sync-schedule", get(list))
        .route("/api/mail/mailboxes/{mailbox}/sync-schedule", put(set))
}

/// Whether the server starts automatic checks. Only `0` turns them off.
pub(crate) fn auto_sync_enabled(value: Option<&str>) -> bool {
    value != Some("0")
}

/// What to do about an account whose checks stopped because it is no
/// longer connected.
fn reconnect(provider: ServiceProvider) -> String {
    match provider {
        ServiceProvider::Gmail => GmailError::SignIn.to_string(),
        _ => OutlookError::SignIn.to_string(),
    }
}

/// One row per connected mail account that has a mailbox, in provider then
/// mailbox order. The scheduler's status wins; an account it has not
/// reported yet shows as waiting with its stored setting. An account that
/// needs sign-in shows as stopped, with the error it stopped on or what to
/// do about it: the scheduler ends its task and forgets its status.
async fn rows(state: &AppState, runtime: &MailRuntime) -> Result<Vec<MailSyncSchedule>, AppError> {
    let connections = state
        .secrets()
        .connections()
        .list()
        .await
        .map_err(|e| AppError::Unavailable(e.to_string()))?;
    let reported = runtime.schedule_status();
    let mut rows = Vec::new();
    for connection in connections {
        let (true, Some(mailbox)) = (connection.provider.multi_account(), connection.mailbox_id)
        else {
            continue;
        };
        let status = reported
            .iter()
            .find(|status| status.mailbox_id == mailbox && status.provider == connection.provider)
            .cloned();
        let mut row = match status {
            Some(status) => status,
            None => MailSyncSchedule {
                automatic: runtime.automatic(&mailbox).await.map_err(error)?,
                active: runtime
                    .active_since(&mailbox)
                    .is_some_and(|since| since.elapsed() < ACTIVE_WINDOW),
                scan: runtime
                    .scan_state(connection.provider, &mailbox)
                    .await
                    .map_err(error)?,
                state: MailCheckState::Waiting,
                account: connection.account,
                provider: connection.provider,
                mailbox_id: mailbox,
                last_check_ms: None,
                next_check_ms: None,
                last_error: None,
            },
        };
        if connection.state != ConnectionState::Connected {
            row.state = MailCheckState::Stopped;
            row.next_check_ms = None;
            row.last_error = row
                .last_error
                .or_else(|| Some(reconnect(connection.provider)));
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| (a.provider.id(), &a.mailbox_id).cmp(&(b.provider.id(), &b.mailbox_id)));
    Ok(rows)
}

async fn list(State(state): State<Arc<AppState>>) -> Result<Json<Vec<MailSyncSchedule>>, AppError> {
    let runtime = runtime(&state)?;
    rows(&state, runtime).await.map(Json)
}

async fn set(
    State(state): State<Arc<AppState>>,
    Path(mailbox): Path<String>,
    body: Result<Json<MailSyncScheduleUpdate>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MailSyncSchedule>, AppError> {
    let Json(update) = body.map_err(|_| {
        AppError::BadRequest("Choose whether to check this mailbox automatically.".into())
    })?;
    let runtime = runtime(&state)?;
    let mut row = rows(&state, runtime)
        .await?
        .into_iter()
        .find(|row| row.mailbox_id == mailbox)
        .ok_or_else(|| AppError::NotFound("This mailbox is not connected.".into()))?;
    runtime
        .set_automatic(&mailbox, update.automatic)
        .await
        .map_err(error)?;
    // The scheduler reports the new setting on its next pass; answer with
    // what it will show then. A stopped mailbox stays stopped either way.
    row.automatic = update.automatic;
    if row.state != MailCheckState::Stopped {
        if !update.automatic {
            row.state = MailCheckState::ManualOnly;
            row.next_check_ms = None;
        } else if row.state == MailCheckState::ManualOnly {
            row.state = MailCheckState::Waiting;
        }
    }
    Ok(Json(row))
}
