//! Local control and the independently scoped task and keybinding sharing listener.
use crate::{error::AppError, routes::paths::HomePath};
use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive},
        Html, IntoResponse, Sse,
    },
    routing::{get, post},
    Extension, Json, Router,
};
use bruhs_core::coordination::{
    AccessScope, BoardLinks, CoordinationError, CoordinationRuntime, ProjectCapabilities,
};
use bruhs_models::coordination::{board::TaskBoard, CoordinationCommand, CoordinationSnapshot};
use serde::Deserialize;
use std::{convert::Infallible, sync::Arc};
use tower_http::compression::{
    predicate::{DefaultPredicate, Predicate, SizeAbove},
    CompressionLayer, CompressionLevel,
};

mod project_threads;
mod provider_updates;
mod task_editor;
mod task_thread;

impl From<CoordinationError> for AppError {
    fn from(error: CoordinationError) -> Self {
        match error {
            CoordinationError::Invalid(message) => Self::BadRequest(message),
            CoordinationError::Conflict(message) => Self::Conflict(message),
            CoordinationError::NotFound(message) => Self::NotFound(message),
            CoordinationError::Unauthorized => Self::Forbidden(error.to_string()),
            error @ CoordinationError::Storage(_) => Self::internal(error),
        }
    }
}

fn runtime(value: Option<Extension<CoordinationRuntime>>) -> Result<CoordinationRuntime, AppError> {
    value.map(|Extension(runtime)| runtime).ok_or_else(|| {
        AppError::Unavailable(
            "Task workspaces are unavailable. Restart the companion server.".into(),
        )
    })
}

pub async fn snapshot(
    value: Option<Extension<CoordinationRuntime>>,
) -> Result<impl IntoResponse, AppError> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(runtime(value)?.snapshot().await),
    ))
}

/// The orchestration board: every task placed in its delivery lane. Branch
/// and pull request lookups refresh in the background; see `TaskBoard`.
pub async fn board(
    value: Option<Extension<CoordinationRuntime>>,
    links: Option<Extension<BoardLinks>>,
) -> Result<impl IntoResponse, AppError> {
    let snapshot = runtime(value)?.snapshot().await;
    let Some(Extension(links)) = links else {
        return Err(AppError::Unavailable(
            "The task board is unavailable. Restart the companion server.".into(),
        ));
    };
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(links.board(&snapshot).await),
    ))
}

/// Only on the main local Workbench router. The sharing listener has no ledger route.
pub async fn engineering() -> Result<impl IntoResponse, AppError> {
    let Some(path) = std::env::var_os("BRUHS_ENGINEERING_DB").map(std::path::PathBuf::from) else {
        return Ok(Json(None));
    };
    let runs =
        tokio::task::spawn_blocking(move || bruhs_core::coordination::engineering_runs(&path))
            .await
            .map_err(AppError::internal)?
            .map_err(|_| AppError::Unavailable("Local check history is unavailable.".into()))?;
    Ok(Json(Some(runs)))
}

pub async fn ui() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(include_str!("coordination/remote.html")),
    )
}

async fn checked_command(
    runtime: &CoordinationRuntime,
    command: CoordinationCommand,
) -> Result<CoordinationSnapshot, AppError> {
    match &command {
        CoordinationCommand::Create { task, .. } | CoordinationCommand::Fanout { task, .. } => {
            HomePath::resolve(&task.project_path).await?;
        }
        CoordinationCommand::SaveSpec { project_path, .. } => {
            HomePath::resolve(project_path).await?;
        }
        _ => {}
    }
    Ok(runtime.command(command).await?)
}

pub async fn command(
    value: Option<Extension<CoordinationRuntime>>,
    Json(command): Json<CoordinationCommand>,
) -> Result<Json<CoordinationSnapshot>, AppError> {
    Ok(Json(checked_command(&runtime(value)?, command).await?))
}

pub async fn prepare_work_item(
    value: Option<Extension<CoordinationRuntime>>,
    Json(request): Json<bruhs_models::workbench_handoff::WorkItemHandoffRequest>,
) -> Result<Json<bruhs_models::workbench_handoff::WorkItemHandoff>, AppError> {
    Ok(Json(runtime(value)?.prepare_work_item(request).await?))
}

pub async fn work_item_handoffs(
    value: Option<Extension<CoordinationRuntime>>,
) -> Result<impl IntoResponse, AppError> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(runtime(value)?.work_item_handoffs().await),
    ))
}

pub async fn work_item_handoff(
    value: Option<Extension<CoordinationRuntime>>,
    Path(id): Path<bruhs_models::ids::ThreadId>,
) -> Result<impl IntoResponse, AppError> {
    let handoff = runtime(value)?.work_item_handoff(&id).await?;
    let task = bruhs_models::workbench_handoff::work_item_draft(&handoff.request)
        .map_err(|error| AppError::BadRequest(error.into()))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({"handoff":handoff,"task":task})),
    ))
}

pub async fn start_work_item(
    value: Option<Extension<CoordinationRuntime>>,
    Path(id): Path<bruhs_models::ids::ThreadId>,
    Json(request): Json<bruhs_models::coordination::NewTask>,
) -> Result<Json<CoordinationSnapshot>, AppError> {
    let runtime = runtime(value)?;
    if runtime.work_item_handoff(&id).await?.started.is_none() {
        HomePath::resolve(&request.project_path).await?;
    }
    runtime.start_work_item(&id, request).await?;
    Ok(Json(runtime.snapshot().await))
}

pub async fn forget_work_item_handoff(
    value: Option<Extension<CoordinationRuntime>>,
    Path(id): Path<bruhs_models::ids::ThreadId>,
) -> Result<StatusCode, AppError> {
    runtime(value)?.forget_work_item_handoff(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ChildWait {
    parent_id: bruhs_models::ids::ThreadId,
    id: bruhs_models::ids::ThreadId,
}

pub async fn wait_for_child(
    value: Option<Extension<CoordinationRuntime>>,
    Json(request): Json<ChildWait>,
) -> Result<Json<bruhs_models::coordination::CoordinatedTask>, AppError> {
    Ok(Json(
        runtime(value)?
            .wait_for_child(&request.parent_id, &request.id)
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct AccessRequest {
    scope: AccessScope,
    lifetime_seconds: u32,
    #[serde(flatten)]
    capabilities: ProjectCapabilities,
}

pub async fn access_list(
    value: Option<Extension<CoordinationRuntime>>,
) -> Result<impl IntoResponse, AppError> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(runtime(value)?.access_grants().await),
    ))
}

pub async fn issue_access(
    value: Option<Extension<CoordinationRuntime>>,
    Json(request): Json<AccessRequest>,
) -> Result<impl IntoResponse, AppError> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(
            runtime(value)?
                .issue_access_with_capabilities(
                    request.scope,
                    request.lifetime_seconds,
                    request.capabilities,
                )
                .await?,
        ),
    ))
}

pub async fn revoke_access(
    value: Option<Extension<CoordinationRuntime>>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    runtime(value)?.revoke_access(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn changes(
    value: Option<Extension<CoordinationRuntime>>,
) -> Result<impl IntoResponse, AppError> {
    let runtime = runtime(value)?;
    Ok(change_stream(runtime, None))
}

fn change_stream(runtime: CoordinationRuntime, token: Option<String>) -> impl IntoResponse {
    let mut receiver = runtime.changes();
    let stream = bruhs_stream::generate(|out| async move {
        out.emit(Ok::<Event, Infallible>(
            Event::default().event("refresh").data("refresh"),
        ))
        .await;
        while receiver.changed().await.is_ok() {
            if let Some(token) = &token {
                if runtime.authorize(token).await.is_err() {
                    break;
                }
            }
            out.emit(Ok(Event::default().event("refresh").data("refresh")))
                .await;
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

struct RemoteState {
    runtime: CoordinationRuntime,
    links: BoardLinks,
    desktop_state: Option<std::path::PathBuf>,
    workbench_dir: Option<std::path::PathBuf>,
    projects: tokio::sync::Mutex<
        Option<(
            std::time::Instant,
            Vec<bruhs_core::linked_projects::Checkout>,
        )>,
    >,
}

impl RemoteState {
    fn usage_root(&self) -> Result<std::path::PathBuf, AppError> {
        self.workbench_dir.clone().ok_or_else(|| {
            AppError::internal(std::io::Error::other(
                "Private workbench directory is unavailable.",
            ))
        })
    }

    async fn authorize_usage_price_editor(&self, bearer: &str) -> Result<(), AppError> {
        if self.runtime.authorize(bearer).await?.edits_usage_prices() {
            Ok(())
        } else {
            Err(CoordinationError::Unauthorized.into())
        }
    }
}

/// Bind this router only after explicit self-hosted access configuration. It
/// contains no life, capture, file, credential, or ordinary-agent API routes.
pub fn remote_router(runtime: CoordinationRuntime, links: BoardLinks) -> Router {
    remote_router_with_state(
        runtime,
        links,
        bruhs_core::delivery::writer::desktop_state_file(),
        bruhs_core::agent_extensions::directory().ok(),
    )
}

fn remote_router_with_state(
    runtime: CoordinationRuntime,
    links: BoardLinks,
    desktop_state: Option<std::path::PathBuf>,
    workbench_dir: Option<std::path::PathBuf>,
) -> Router {
    Router::new().route("/", get(|| async { Html(include_str!("coordination/remote.html")) }))
        .route("/favicon.ico", get(|| async { StatusCode::NO_CONTENT }))
        .route("/manifest.webmanifest", get(|| async {
            ([(header::CONTENT_TYPE, "application/manifest+json")], r##"{"id":"/","name":"Bruhs tasks","short_name":"Bruhs","start_url":"/","scope":"/","display":"standalone","background_color":"#141210","theme_color":"#141210","icons":[{"src":"/icon-512.png","sizes":"512x512","type":"image/png","purpose":"any"},{"src":"/icon.svg","sizes":"any","type":"image/svg+xml","purpose":"any"}]}"##)
        }))
        .route("/icon.svg", get(|| async {
            ([(header::CONTENT_TYPE, "image/svg+xml")], include_str!("../../../../packaging/icons/master.svg"))
        }))
        .route("/icon-512.png", get(|| async {
            ([(header::CONTENT_TYPE, "image/png")], include_bytes!("coordination/icon-512.png").as_slice())
        }))
        .merge(Router::new()
            .route("/api/projects/scheduled-tasks/{id}/deliveries", get(super::reactive::webhook_deliveries))
            .route("/api/projects/scheduled-tasks/{id}/deliveries/{delivery}", get(super::reactive::webhook_delivery))
            .route_layer(axum::middleware::from_fn_with_state(runtime.clone(), authorize_delivery_read)))
        .route("/api/projects", get(remote_projects))
        .merge(provider_updates::routes())
        .merge(project_threads::routes())
        .merge(task_editor::routes(runtime.clone()))
        .merge(task_thread::routes(runtime.clone()))
        .route("/api/projects/usage", get(remote_project_usage))
        .route("/api/projects/usage/history", get(remote_project_usage_history))
        .route("/api/projects/usage/model-prices", get(remote_usage_model_prices).post(edit_remote_usage_model_prices))
        .route("/api/projects/scheduled-tasks", get(remote_scheduled_tasks))
        .route("/api/projects/scheduled-tasks/{id}", axum::routing::delete(delete_remote_schedule))
        .route("/api/projects/scheduled-tasks/{id}/enabled", axum::routing::put(set_remote_schedule_enabled))
        .route("/api/projects/scheduled-tasks/{id}/runs/{request}", axum::routing::put(run_remote_schedule))
        .route("/api/projects/names", post(rename_remote_projects))
        .route("/api/keybindings/open", post(open_remote_keybindings))
        .route("/api/keybindings", get(remote_keybindings).post(edit_remote_keybinding))
        .route("/api/tasks", get(remote_snapshot))
        .route("/api/board", get(remote_board))
        .route("/api/commands", post(remote_command))
        .route("/api/proposals", post(remote_proposal))
        .route("/api/changes", get(remote_changes))
        .route("/api/tasks/{id}/worktree", get(remote_worktree))
        .layer(axum::extract::DefaultBodyLimit::max(bruhs_models::logic::composer_text::MESSAGE_CHAR_LIMIT * 4))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store")))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(header::REFERRER_POLICY, axum::http::HeaderValue::from_static("no-referrer")))
        .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(header::CONTENT_SECURITY_POLICY, axum::http::HeaderValue::from_static("default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")))
        .with_state(Arc::new(RemoteState { runtime, links, desktop_state, workbench_dir, projects: Default::default() }))
        // The page's web fonts, outside the no-store layer so phones cache them.
        .merge(super::fonts::router())
        .layer(remote_response_compression())
}

// First tested size with positive HTTP/TCP payload savings in every small-body
// fixture. See docs/performance.md.
const MIN_REMOTE_COMPRESS_BYTES: u16 = 768;

fn remote_response_compression() -> CompressionLayer<impl Predicate> {
    // Keep finite responses cheap; the default predicate leaves SSE immediate.
    // Quality tradeoffs: docs/performance.md.
    CompressionLayer::new()
        .gzip(true)
        .no_br()
        .no_deflate()
        .no_zstd()
        .quality(CompressionLevel::Fastest)
        .compress_when(
            DefaultPredicate::new()
                .and(SizeAbove::new(MIN_REMOTE_COMPRESS_BYTES))
                .and(
                    |status: StatusCode,
                     _: axum::http::Version,
                     _: &HeaderMap,
                     _: &axum::http::Extensions| { status.is_success() },
                ),
        )
}

fn token(headers: &HeaderMap) -> Result<String, AppError> {
    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin = origin
            .to_str()
            .ok()
            .and_then(|origin| reqwest::Url::parse(origin).ok())
            .ok_or_else(|| AppError::Forbidden("Use the paired host's own task page.".into()))?;
        let host = headers
            .get(header::HOST)
            .and_then(|host| host.to_str().ok())
            .unwrap_or("");
        let origin = origin.origin().ascii_serialization();
        let authority = origin.split_once("://").map_or("", |(_, host)| host);
        if authority != host {
            return Err(AppError::Forbidden(
                "Cross-origin task requests are not accepted.".into(),
            ));
        }
    }
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::Forbidden("Pair this device with a local owner-issued access token.".into())
        })
}

use bruhs_models::logic::keybindings::{EnvironmentKeybindings, KeybindingEdit};

async fn remote_projects(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let bearer = token(&headers)?;
    if !matches!(
        state.runtime.authorize(&bearer).await?,
        AccessScope::Projects
            | AccessScope::ProjectUsage { .. }
            | AccessScope::ProjectUsageHistory { .. }
            | AccessScope::ProjectNames
            | AccessScope::ProjectSchedules { .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    let mut cached = state.projects.lock().await;
    if cached
        .as_ref()
        .is_none_or(|(time, _)| time.elapsed() >= std::time::Duration::from_secs(10))
    {
        let file = state
            .desktop_state
            .clone()
            .ok_or_else(|| AppError::Unavailable("The host has no desktop workspace.".into()))?;
        let projects = bruhs_core::linked_projects::inventory(file)
            .await
            .map_err(|_| {
                AppError::Unavailable("Could not read the host’s saved projects.".into())
            })?;
        *cached = Some((std::time::Instant::now(), projects));
    }
    let grant = state.runtime.authorize_grant(&bearer).await?;
    let scope = grant.scope;
    let usage = scope.shares_usage();
    let usage_history = scope.shares_usage_history();
    let edit_usage_prices = scope.edits_usage_prices();
    let conversations = matches!(
        scope,
        AccessScope::ProjectSchedules {
            edit: true,
            conversations: true,
            ..
        }
    );
    let read_threads = matches!(
        scope,
        AccessScope::ProjectSchedules {
            read_threads: true,
            ..
        }
    );
    let reply_threads = read_threads
        && matches!(
            scope,
            AccessScope::ProjectSchedules {
                reply_threads: true,
                ..
            }
        );
    let task_edit = matches!(scope, AccessScope::ProjectSchedules { edit: true, .. });
    let (editable, schedules, toggle, run, delete, deliveries) = match scope {
        AccessScope::ProjectUsage { rename } | AccessScope::ProjectUsageHistory { rename, .. } => {
            (rename, false, false, false, false, false)
        }
        AccessScope::Projects => (false, false, false, false, false, false),
        AccessScope::ProjectNames => (true, false, false, false, false, false),
        AccessScope::ProjectSchedules {
            rename,
            toggle,
            run,
            delete,
            deliveries,
            ..
        } => (rename, true, toggle, run, delete, deliveries),
        _ => return Err(CoordinationError::Unauthorized.into()),
    };
    Ok((
        [
            (
                "x-bruhs-provider-updates",
                grant.provider_updates.to_string(),
            ),
            ("x-bruhs-edit-project-names", editable.to_string()),
            ("x-bruhs-read-scheduled-tasks", schedules.to_string()),
            ("x-bruhs-toggle-scheduled-tasks", toggle.to_string()),
            ("x-bruhs-run-scheduled-tasks", run.to_string()),
            ("x-bruhs-delete-scheduled-tasks", delete.to_string()),
            ("x-bruhs-webhook-deliveries", deliveries.to_string()),
            ("x-bruhs-read-usage", usage.to_string()),
            ("x-bruhs-read-usage-history", usage_history.to_string()),
            ("x-bruhs-edit-usage-prices", edit_usage_prices.to_string()),
            ("x-bruhs-edit-scheduled-tasks", task_edit.to_string()),
            ("x-bruhs-task-conversations", conversations.to_string()),
            ("x-bruhs-read-task-threads", read_threads.to_string()),
            (
                "x-bruhs-start-project-threads",
                grant.start_project_threads.to_string(),
            ),
            (
                "x-bruhs-share-project-threads",
                grant.share_project_threads.to_string(),
            ),
            ("x-bruhs-reply-task-threads", reply_threads.to_string()),
        ],
        Json(
            cached
                .as_ref()
                .map(|(_, projects)| projects.clone())
                .unwrap_or_default(),
        ),
    ))
}

async fn remote_project_usage(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let bearer = token(&headers)?;
    if !state.runtime.authorize(&bearer).await?.shares_usage() {
        return Err(CoordinationError::Unauthorized.into());
    }
    let accounts = bruhs_core::usage_hubs::linked::device_report().await;
    if !state.runtime.authorize(&bearer).await?.shares_usage() {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(accounts)))
}

async fn remote_project_usage_history(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    axum::extract::Query(period): axum::extract::Query<
        bruhs_models::agent_extensions::UsageHistoryPeriod,
    >,
) -> Result<impl IntoResponse, AppError> {
    use bruhs_core::agent_extensions::dashboard::snapshot_for_dashboard_at;

    let bearer = token(&headers)?;
    if !state
        .runtime
        .authorize(&bearer)
        .await?
        .shares_usage_history()
    {
        return Err(CoordinationError::Unauthorized.into());
    }
    let root = state.usage_root()?;
    if bruhs_core::agent_extensions::UsageHistoryRange::from_period(period).is_none() {
        return Err(AppError::BadRequest(
            "Choose a current rolling 24-hour period or a range from 1 to 90 days.".into(),
        ));
    }
    let history =
        tokio::task::spawn_blocking(move || snapshot_for_dashboard_at(&root, period, false))
            .await
            .map_err(AppError::internal)?
            .map(bruhs_models::agent_extensions::SharedUsageHistory::from)
            .map_err(AppError::internal)?;
    if !state
        .runtime
        .authorize(&bearer)
        .await?
        .shares_usage_history()
    {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok((
        [
            (header::CACHE_CONTROL, "no-store"),
            (
                header::HeaderName::from_static("x-bruhs-usage-provider-filter"),
                "1",
            ),
        ],
        Json(history),
    ))
}

async fn remote_usage_model_prices(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let bearer = token(&headers)?;
    state.authorize_usage_price_editor(&bearer).await?;
    let root = state.usage_root()?;
    let rows = tokio::task::spawn_blocking(move || {
        bruhs_core::agent_extensions::usage_model_pricing_at(&root)
    })
    .await
    .map_err(AppError::internal)?
    .map_err(AppError::internal)?;
    state.authorize_usage_price_editor(&bearer).await?;
    Ok(Json(rows))
}

async fn edit_remote_usage_model_prices(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Json(changes): Json<Vec<bruhs_models::agent_extensions::UsageModelPricingChange>>,
) -> Result<StatusCode, AppError> {
    use std::io::ErrorKind;

    let bearer = token(&headers)?;
    state.authorize_usage_price_editor(&bearer).await?;
    let root = state.usage_root()?;
    tokio::task::spawn_blocking(move || {
        bruhs_core::agent_extensions::edit_usage_model_prices_at(&root, changes)
    })
    .await
    .map_err(AppError::internal)?
    .map_err(|error| match error.kind() {
        ErrorKind::InvalidInput => AppError::BadRequest(error.to_string()),
        ErrorKind::AlreadyExists => AppError::Conflict(error.to_string()),
        _ => AppError::internal(error),
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn authorize_delivery_read(
    State(runtime): State<CoordinationRuntime>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, AppError> {
    let bearer = token(request.headers())?;
    let allowed = async || -> Result<(), AppError> {
        match runtime.authorize(&bearer).await? {
            AccessScope::ProjectSchedules {
                deliveries: true, ..
            } => Ok(()),
            _ => Err(CoordinationError::Unauthorized.into()),
        }
    };
    allowed().await?;
    let response = next.run(request).await;
    allowed().await?;
    Ok(response)
}

async fn remote_scheduled_tasks(
    State(state): State<Arc<RemoteState>>,
    reactive: Option<axum::Extension<bruhs_core::reactive::ReactiveRuntime>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let bearer = token(&headers)?;
    let AccessScope::ProjectSchedules { read_threads, .. } =
        state.runtime.authorize(&bearer).await?
    else {
        return Err(CoordinationError::Unauthorized.into());
    };
    let reactive = reactive
        .ok_or_else(|| AppError::Unavailable("The automation host is unavailable.".into()))?;
    let tasks = reactive
        .linked_schedule_inventory(read_threads)
        .await
        .map_err(|_| AppError::Unavailable("Could not read scheduled tasks.".into()))?;
    if !matches!(
        state.runtime.authorize(&bearer).await?,
        AccessScope::ProjectSchedules { .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(tasks)))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleEnabled {
    enabled: bool,
}

async fn set_remote_schedule_enabled(
    State(state): State<Arc<RemoteState>>,
    reactive: Option<axum::Extension<bruhs_core::reactive::ReactiveRuntime>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(edit): Json<ScheduleEnabled>,
) -> Result<impl IntoResponse, AppError> {
    let bearer = token(&headers)?;
    if !matches!(
        state.runtime.authorize(&bearer).await?,
        AccessScope::ProjectSchedules { toggle: true, .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    let reactive = reactive
        .ok_or_else(|| AppError::Unavailable("The automation host is unavailable.".into()))?;
    let task = reactive
        .set_linked_schedule_enabled(id, edit.enabled)
        .await
        .map_err(|err| match err {
            bruhs_core::reactive::ReactiveError::Storage(_) => {
                AppError::Unavailable("The host could not save the scheduled task.".into())
            }
            other => AppError::from(other),
        })?;
    if !matches!(
        state.runtime.authorize(&bearer).await?,
        AccessScope::ProjectSchedules { toggle: true, .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok(Json(task))
}

async fn delete_remote_schedule(
    State(state): State<Arc<RemoteState>>,
    reactive: Option<axum::Extension<bruhs_core::reactive::ReactiveRuntime>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    let scope = state.runtime.authorize(&token(&headers)?).await?;
    if !matches!(scope, AccessScope::ProjectSchedules { delete: true, .. }) {
        return Err(CoordinationError::Unauthorized.into());
    }
    let reactive = reactive
        .ok_or_else(|| AppError::Unavailable("The automation host is unavailable.".into()))?;
    reactive
        .delete_linked_schedule(id)
        .await
        .map_err(|err| match err {
            bruhs_core::reactive::ReactiveError::Storage(_) => {
                AppError::Unavailable("The host could not delete the scheduled task.".into())
            }
            other => AppError::from(other),
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run_remote_schedule(
    State(state): State<Arc<RemoteState>>,
    reactive: Option<axum::Extension<bruhs_core::reactive::ReactiveRuntime>>,
    Path((id, request)): Path<(String, bruhs_models::Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    let scope = state.runtime.authorize(&token(&headers)?).await?;
    if !matches!(scope, AccessScope::ProjectSchedules { run: true, .. }) {
        return Err(CoordinationError::Unauthorized.into());
    }
    let reactive = reactive
        .ok_or_else(|| AppError::Unavailable("The automation host is unavailable.".into()))?;
    reactive
        .run_linked_schedule(id, request)
        .await
        .map_err(|err| match err {
            bruhs_core::reactive::ReactiveError::Storage(_) => {
                AppError::Unavailable("The host could not queue the scheduled task.".into())
            }
            other => AppError::from(other),
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn rename_remote_projects(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Json(edit): Json<bruhs_core::linked_projects::names::Rename>,
) -> Result<StatusCode, AppError> {
    let bearer = token(&headers)?;
    let mut cache = state.projects.lock().await;
    if !matches!(
        state.runtime.authorize(&bearer).await?,
        AccessScope::ProjectNames
            | AccessScope::ProjectUsage { rename: true }
            | AccessScope::ProjectUsageHistory { rename: true, .. }
            | AccessScope::ProjectSchedules { rename: true, .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    let path = state
        .desktop_state
        .clone()
        .ok_or_else(|| AppError::Unavailable("The host has no desktop workspace.".into()))?;
    tokio::task::spawn_blocking(move || {
        bruhs_core::linked_projects::names::rename(&path, &edit, false)
    })
    .await
    .map_err(AppError::internal)?
    .map_err(|err| match err.kind() {
        std::io::ErrorKind::InvalidInput => AppError::BadRequest(err.to_string()),
        std::io::ErrorKind::WouldBlock => AppError::Conflict(err.to_string()),
        std::io::ErrorKind::NotFound => {
            AppError::NotFound("This checkout is no longer available.".into())
        }
        _ => AppError::Unavailable("Could not save the project name on this host.".into()),
    })?;
    *cache = None;
    drop(cache);
    Ok(StatusCode::NO_CONTENT)
}

async fn open_remote_keybindings(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    if state.runtime.authorize(&token(&headers)?).await?
        != (AccessScope::Keybindings { editable: true })
    {
        return Err(CoordinationError::Unauthorized.into());
    }
    let path = state.desktop_state.clone().ok_or_else(|| {
        AppError::Unavailable("Desktop settings are unavailable on this host.".into())
    })?;
    tokio::task::spawn_blocking(move || bruhs_core::keybinding_file::open_environment_file(&path))
        .await
        .map_err(AppError::internal)?
        .map_err(|_| {
            AppError::Unavailable(
                "The host could not open its keybindings file in its configured editor.".into(),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remote_keybindings(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<Json<EnvironmentKeybindings>, AppError> {
    host_keybindings(state, headers, None).await
}
async fn edit_remote_keybinding(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Json(edit): Json<KeybindingEdit>,
) -> Result<Json<EnvironmentKeybindings>, AppError> {
    host_keybindings(state, headers, Some(edit)).await
}
async fn host_keybindings(
    state: Arc<RemoteState>,
    headers: HeaderMap,
    edit: Option<KeybindingEdit>,
) -> Result<Json<EnvironmentKeybindings>, AppError> {
    let AccessScope::Keybindings { editable } = state.runtime.authorize(&token(&headers)?).await?
    else {
        return Err(CoordinationError::Unauthorized.into());
    };
    if edit.is_some() && !editable {
        return Err(CoordinationError::Unauthorized.into());
    }
    let path = state.desktop_state.clone().ok_or_else(|| {
        AppError::Unavailable("Desktop settings are unavailable on this host.".into())
    })?;
    let rules = tokio::task::spawn_blocking(move || {
        bruhs_core::keybinding_file::environment_rules(&path, edit.as_ref())
    })
    .await
    .map_err(AppError::internal)?
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::InvalidInput => AppError::BadRequest(e.to_string()),
        std::io::ErrorKind::WouldBlock => AppError::Conflict(e.to_string()),
        _ => AppError::internal(e),
    })?;
    Ok(Json(EnvironmentKeybindings { editable, rules }))
}

async fn remote_snapshot(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<Json<CoordinationSnapshot>, AppError> {
    let scope = state.runtime.authorize(&token(&headers)?).await?;
    Ok(Json(state.runtime.scoped_snapshot(&scope).await?))
}

/// A guest's scoped snapshot carries no paths, so its board never reads a
/// branch or pull request; the owner's board matches the local one.
async fn remote_board(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<Json<TaskBoard>, AppError> {
    let scope = state.runtime.authorize(&token(&headers)?).await?;
    let snapshot = state.runtime.scoped_snapshot(&scope).await?;
    Ok(Json(state.links.board(&snapshot).await))
}

async fn remote_command(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Json(command): Json<CoordinationCommand>,
) -> Result<Json<CoordinationSnapshot>, AppError> {
    if state.runtime.authorize(&token(&headers)?).await? != AccessScope::Owner {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok(Json(checked_command(&state.runtime, command).await?))
}

/// The owner's task panel on a paired device: the same worktree view as
/// the local one, sizes included. Guests have no worktree.
async fn remote_worktree(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Path(id): Path<bruhs_models::ids::ThreadId>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<impl IntoResponse, AppError> {
    if state.runtime.authorize(&token(&headers)?).await? != AccessScope::Owner {
        return Err(CoordinationError::Unauthorized.into());
    }
    let measure = query.get("measure").is_some_and(|value| value == "true");
    Ok(Json(state.runtime.task_worktree(&id, measure).await?))
}

#[derive(Deserialize)]
struct ProposalRequest {
    text: String,
}
async fn remote_proposal(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
    Json(request): Json<ProposalRequest>,
) -> Result<impl IntoResponse, AppError> {
    let scope = state.runtime.authorize(&token(&headers)?).await?;
    Ok(Json(state.runtime.propose(&scope, request.text).await?))
}

async fn remote_changes(
    State(state): State<Arc<RemoteState>>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let token = token(&headers)?;
    if matches!(
        state.runtime.authorize(&token).await?,
        AccessScope::Keybindings { .. }
            | AccessScope::Projects
            | AccessScope::ProjectUsage { .. }
            | AccessScope::ProjectUsageHistory { .. }
            | AccessScope::ProjectNames
            | AccessScope::ProjectSchedules { .. }
    ) {
        return Err(CoordinationError::Unauthorized.into());
    }
    Ok(change_stream(state.runtime.clone(), Some(token)))
}

#[cfg(test)]
mod tests;
