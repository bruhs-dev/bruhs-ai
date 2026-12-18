//! Native local-context endpoint. Browser requests cannot read this private timeline.
use crate::error::AppError;
use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    Json,
};
use bruhs_core::AppState;
use bruhs_models::LocalFocusObservation;
use std::sync::Arc;

fn authorize(headers: &HeaderMap) -> Result<(), AppError> {
    let local = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|value| !value.contains('@'))
        .and_then(|s| s.parse::<axum::http::uri::Authority>().ok())
        .is_some_and(|a| matches!(a.host(), "127.0.0.1" | "[::1]") && a.port_u16().is_some());
    if !local
        || headers.get_all(header::HOST).iter().count() != 1
        || headers.contains_key(header::ORIGIN)
        || headers.contains_key("sec-fetch-site")
        || headers
            .get("x-bruhs-local-context")
            .is_none_or(|v| v != "1")
    {
        return Err(AppError::Forbidden(
            "Local context requires the native loopback client.".into(),
        ));
    }
    Ok(())
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<
    (
        [(header::HeaderName, &'static str); 1],
        Json<Vec<LocalFocusObservation>>,
    ),
    AppError,
> {
    authorize(&headers)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(state.meetings().list_local_focus(&id).await?),
    ))
}

pub async fn append(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(sample): Json<LocalFocusObservation>,
) -> Result<StatusCode, AppError> {
    authorize(&headers)?;
    if sample.meeting_id != id {
        return Err(AppError::BadRequest("Local focus meeting mismatch.".into()));
    }
    state.meetings().append_local_focus(sample).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
