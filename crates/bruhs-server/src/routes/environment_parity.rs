//! Server endpoints for managed relay settings and its offline webhook
//! mailbox, Simlock device pools and durable device access policies.
use crate::error::AppError;
use axum::{
    extract::{Extension, Path},
    Json,
};
use bruhs_core::{
    relay_mailbox::{RelayMailbox, RelayMailboxError},
    simlock::{SimlockError, SimlockPool},
};
use bruhs_models::environment_parity::{
    DevicePolicyUpdate, FlushWebhooksResponse, RelayConfig, RelaySnapshot, SimlockHostSpec,
    SimlockPoolSnapshot, SimlockProbeResult,
};
use bruhs_models::Uuid;

fn now_ms() -> i64 {
    bruhs_models::EpochMs::now().as_millis()
}

fn relay_err(err: RelayMailboxError) -> AppError {
    match err {
        RelayMailboxError::Invalid(msg) => AppError::BadRequest(msg),
        RelayMailboxError::Refused(msg) => AppError::Forbidden(msg),
        other => AppError::internal(other),
    }
}

fn simlock_err(err: SimlockError) -> AppError {
    match err {
        SimlockError::Invalid(msg) => AppError::BadRequest(msg),
        SimlockError::Refused(msg) => AppError::Forbidden(msg),
        SimlockError::NotFound(msg) => AppError::NotFound(msg),
        SimlockError::Conflict(msg) => AppError::Conflict(msg),
        other => AppError::internal(other),
    }
}

pub async fn relay_update(
    Extension(mailbox): Extension<RelayMailbox>,
    Json(config): Json<RelayConfig>,
) -> Result<Json<RelaySnapshot>, AppError> {
    mailbox
        .update_config(config, now_ms())
        .await
        .map(Json)
        .map_err(relay_err)
}

pub async fn relay_flush_webhooks(
    Extension(mailbox): Extension<RelayMailbox>,
) -> Result<Json<FlushWebhooksResponse>, AppError> {
    let now = now_ms();
    let (ready, expired) = mailbox.drain_ready(now).await.map_err(relay_err)?;
    let flushed = ready.len();
    let remaining = mailbox.snapshot(now).await.held_webhook_count;
    Ok(Json(FlushWebhooksResponse {
        flushed,
        expired,
        failed: 0,
        remaining,
    }))
}

pub(crate) fn simlock_policy() -> axum::routing::MethodRouter<crate::config::ServerState> {
    axum::routing::get(simlock_snapshot).put(simlock_set_policy)
}

async fn simlock_snapshot(
    axum::extract::State(config): axum::extract::State<std::sync::Arc<crate::config::Config>>,
    headers: axum::http::HeaderMap,
    Extension(pool): Extension<SimlockPool>,
) -> Result<Json<SimlockPoolSnapshot>, AppError> {
    if !config.access.owner_request(&headers) {
        return Err(AppError::Forbidden(
            "Read Simlock details from the local desktop app.".into(),
        ));
    }
    Ok(Json(pool.snapshot(now_ms()).await))
}

pub async fn simlock_set_policy(
    Extension(pool): Extension<SimlockPool>,
    Json(update): Json<DevicePolicyUpdate>,
) -> Result<Json<SimlockPoolSnapshot>, AppError> {
    pool.set_policy(update.policy, now_ms())
        .await
        .map(Json)
        .map_err(simlock_err)
}

pub async fn simlock_upsert_host(
    Extension(pool): Extension<SimlockPool>,
    Json(spec): Json<SimlockHostSpec>,
) -> Result<Json<SimlockPoolSnapshot>, AppError> {
    pool.upsert_host(spec, now_ms())
        .await
        .map(Json)
        .map_err(simlock_err)
}

pub async fn simlock_remove_host(
    Extension(pool): Extension<SimlockPool>,
    Path(id): Path<Uuid>,
) -> Result<Json<SimlockPoolSnapshot>, AppError> {
    pool.remove_host(id, now_ms())
        .await
        .map(Json)
        .map_err(simlock_err)
}

pub async fn simlock_probe_host(
    Extension(pool): Extension<SimlockPool>,
    Path(id): Path<Uuid>,
) -> Result<Json<SimlockProbeResult>, AppError> {
    pool.probe_host(id).await.map(Json).map_err(simlock_err)
}

pub async fn simlock_release_lease(
    Extension(pool): Extension<SimlockPool>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, AppError> {
    let released = pool.release_lease(id).await.map_err(simlock_err)?;
    Ok(Json(serde_json::json!({ "released": released })))
}

#[cfg(test)]
mod tests;
