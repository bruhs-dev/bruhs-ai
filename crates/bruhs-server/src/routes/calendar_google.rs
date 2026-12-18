use axum::{
    extract::{Path, Query, State},
    response::{Html, IntoResponse},
    Json,
};
use bruhs_core::{AppState, GoogleCalendarHandleError, StartOAuthResponse};
use bruhs_models::api::StartOAuthRequest;
use bruhs_models::GoogleCalendarSyncState;
use serde::Deserialize;
use std::sync::Arc;

use crate::error::AppError;

/// POST /api/calendar/google/oauth/start — add a Google Calendar account.
/// The optional body's `login_hint` preselects an address in Google's
/// account chooser; whichever account signs in is added (or updated).
pub async fn oauth_start(
    State(state): State<Arc<AppState>>,
    body: Option<Json<StartOAuthRequest>>,
) -> Result<Json<StartOAuthResponse>, AppError> {
    let request = body.map(|Json(body)| body).unwrap_or_default();
    state
        .google_calendar()
        .start_oauth(request.login_hint.as_deref())
        .map(Json)
        .map_err(handle_err_to_app)
}

#[derive(Deserialize)]
pub struct OAuthCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// GET /api/calendar/google/oauth/callback
pub async fn oauth_callback(
    State(state): State<Arc<AppState>>,
    Query(q): Query<OAuthCallbackQuery>,
) -> impl IntoResponse {
    if let Some(err) = q.error.as_deref() {
        return Html(error_page(&format!("Google returned: {err}"))).into_response();
    }
    let (code, state_token) = match (q.code, q.state) {
        (Some(c), Some(s)) => (c, s),
        _ => return Html(error_page("Missing code or state parameter")).into_response(),
    };
    match state
        .google_calendar()
        .complete_oauth(&code, &state_token)
        .await
    {
        Ok(_account) => Html(success_page()).into_response(),
        Err(GoogleCalendarHandleError::InvalidState) => Html(error_page(
            "OAuth state expired or unrecognized — try Connect again.",
        ))
        .into_response(),
        Err(e) => Html(error_page(&format!("OAuth failed: {e}"))).into_response(),
    }
}

/// POST /api/calendar/google/accounts/{account}/disconnect — disconnect one
/// account (its tokens, calendars and sync state); the others stay.
pub async fn disconnect_account(
    State(state): State<Arc<AppState>>,
    Path(account): Path<String>,
) -> Result<(), AppError> {
    state
        .google_calendar()
        .disconnect(&account)
        .await
        .map_err(handle_err_to_app)
}

/// POST /api/calendar/google/accounts/{account}/pause — stop syncing one
/// account; its sign-in, calendars and events stay.
pub async fn pause_account(
    State(state): State<Arc<AppState>>,
    Path(account): Path<String>,
) -> Result<(), AppError> {
    state
        .google_calendar()
        .set_paused(&account, true)
        .await
        .map_err(handle_err_to_app)
}

/// POST /api/calendar/google/accounts/{account}/resume — sync a paused
/// account again, at once.
pub async fn resume_account(
    State(state): State<Arc<AppState>>,
    Path(account): Path<String>,
) -> Result<(), AppError> {
    state
        .google_calendar()
        .set_paused(&account, false)
        .await
        .map_err(handle_err_to_app)
}

/// GET /api/calendar/google/state — one entry per connected account; `[]`
/// when none is connected.
pub async fn get_state(State(state): State<Arc<AppState>>) -> Json<Vec<GoogleCalendarSyncState>> {
    Json(state.google_calendar().state().await)
}

/// POST /api/calendar/google/sync — trigger an immediate sync tick.
pub async fn force_sync(State(state): State<Arc<AppState>>) -> Result<(), AppError> {
    state.google_calendar().force_sync();
    Ok(())
}

/// GET /api/calendar/google/calendars — every account's calendars, each
/// naming its account.
pub async fn list_calendars(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<bruhs_models::Calendar>>, AppError> {
    state
        .google_calendar()
        .list_calendars()
        .await
        .map(Json)
        .map_err(handle_err_to_app)
}

#[derive(serde::Deserialize)]
pub struct PatchCalendarRequest {
    pub sync_enabled: bool,
}

/// PATCH /api/calendar/google/calendars/{id}
pub async fn patch_calendar(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(body): Json<PatchCalendarRequest>,
) -> Result<Json<bruhs_models::Calendar>, AppError> {
    match state
        .google_calendar()
        .patch_calendar(&id, body.sync_enabled)
        .await
    {
        Ok(Some(c)) => Ok(Json(c)),
        Ok(None) => Err(AppError::NotFound(format!("unknown calendar id: {id}"))),
        Err(e) => Err(handle_err_to_app(e)),
    }
}

fn handle_err_to_app(e: GoogleCalendarHandleError) -> AppError {
    match e {
        GoogleCalendarHandleError::NotConfigured(inner) => AppError::BadRequest(format!("{inner}")),
        GoogleCalendarHandleError::InvalidState => {
            AppError::BadRequest("invalid or expired OAuth state".into())
        }
        GoogleCalendarHandleError::UnknownAccount(account) => {
            AppError::NotFound(format!("unknown Google Calendar account: {account}"))
        }
        other => AppError::internal(other),
    }
}

fn success_page() -> String {
    r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Connected — bruhs</title>
<style>
  body { font-family: -apple-system, BlinkMacSystemFont, system-ui, sans-serif;
         background: #1a1614; color: #e6cfb8; padding: 4rem 2rem; text-align: center; }
  h1 { font-size: 1.4rem; font-weight: 600; margin-bottom: .5rem; }
  p { color: #a08d76; font-size: 0.95rem; }
</style></head>
<body>
  <h1>Google Calendar connected</h1>
  <p>You can close this tab and return to bruhs.</p>
</body></html>"#
        .to_string()
}

fn error_page(message: &str) -> String {
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><title>OAuth failed — bruhs</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, system-ui, sans-serif;
         background: #1a1614; color: #e6cfb8; padding: 4rem 2rem; text-align: center; }}
  h1 {{ font-size: 1.4rem; font-weight: 600; margin-bottom: .5rem; color: #e89191; }}
  p {{ color: #a08d76; font-size: 0.95rem; }}
  code {{ font-family: ui-monospace, monospace; background: #2a2421; padding: .15rem .35rem; border-radius: 3px; }}
</style></head>
<body>
  <h1>Could not connect Google Calendar</h1>
  <p><code>{}</code></p>
  <p>You can close this tab and try again from bruhs.</p>
</body></html>"#,
        html_escape(message)
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests;
