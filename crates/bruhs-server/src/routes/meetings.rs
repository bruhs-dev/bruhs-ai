use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    Json,
};
use bruhs_core::meetings::MeetingPatch;
use bruhs_core::{AppState, CreateThreadError, RefreshedTranscript, TranscriptError};
use bruhs_models::api::Thread;
use bruhs_models::ids::{MeetingId, PersonId, SpeakerId, ThreadId};
use bruhs_models::{Meeting, MeetingStatus, TranscriptSegment};
use serde::Deserialize;
use std::sync::Arc;

use crate::error::AppError;
use bruhs_core::meetings::MeetingDeletion;

pub fn router() -> axum::Router<crate::config::ServerState> {
    use axum::routing::{delete, get};
    axum::Router::new()
        .route("/api/meetings", get(list_meetings).post(create_meeting))
        .route(
            "/api/meetings/{id}/local-focus",
            get(super::local_focus::list).post(super::local_focus::append),
        )
        .route(
            "/api/meetings/{id}",
            get(get_meeting).delete(delete_meeting),
        )
        .route("/api/meetings/{id}/matching", delete(delete_matching))
}

async fn delete_matching(
    State(state): State<Arc<AppState>>,
    State(config): State<Arc<crate::config::Config>>,
    Path(id): Path<MeetingId>,
    headers: HeaderMap,
    Json(expected): Json<MeetingDeletion>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    if !config.access.owner_request(&headers) {
        return Err(AppError::Forbidden(
            "Meeting deletion requires the local owner.".into(),
        ));
    }
    let status = delete_record(&state, id, Some(expected)).await?;
    Ok((status, [(MeetingDeletion::CONFIRMED, "1")]))
}

#[derive(Deserialize)]
pub struct CreateMeetingRequest {
    pub title: String,
    pub started_at_ms: f64,
    #[serde(default)]
    pub calendar_event_id: Option<String>,
}

#[derive(Deserialize)]
pub struct StopMeetingRequest {
    pub ended_at_ms: f64,
}

/// GET /api/meetings
pub async fn list_meetings(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<Meeting>>, AppError> {
    Ok(Json(state.meetings().list_meetings().await?))
}

/// POST /api/meetings
pub async fn create_meeting(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateMeetingRequest>,
) -> Result<Json<Meeting>, AppError> {
    let title = body.title.trim();
    if title.is_empty() {
        return Err(AppError::BadRequest("title must not be empty".into()));
    }
    let mut m = Meeting::new(title, body.started_at_ms);
    m.calendar_event_id = body.calendar_event_id;
    Ok(Json(state.meetings().create_meeting(m).await?))
}

/// GET /api/meetings/:id
pub async fn get_meeting(
    State(state): State<Arc<AppState>>,
    Path(id): Path<MeetingId>,
) -> Result<Json<Meeting>, AppError> {
    state
        .meetings()
        .get_meeting(id.as_str())
        .await?
        .map(Json)
        .ok_or_else(|| meeting_not_found(&id))
}

fn meeting_not_found(id: &MeetingId) -> AppError {
    AppError::NotFound(format!("meeting not found: {id}"))
}

/// POST /api/meetings/:id/stop
pub async fn stop_meeting(
    State(state): State<Arc<AppState>>,
    Path(id): Path<MeetingId>,
    Json(body): Json<StopMeetingRequest>,
) -> Result<Json<Meeting>, AppError> {
    state
        .meetings()
        .patch_meeting(
            &id,
            MeetingPatch {
                title: None,
                status: Some(MeetingStatus::Ended),
                ended_at_ms: Some(body.ended_at_ms),
            },
        )
        .await?
        .map(Json)
        .ok_or_else(|| meeting_not_found(&id))
}

#[derive(Debug, Deserialize)]
pub struct PatchSpeakerBody {
    pub label: String,
}

/// PATCH /api/meetings/:id/speakers/:speaker_id — 404 for an unknown
/// meeting or speaker.
pub async fn patch_speaker(
    State(state): State<Arc<AppState>>,
    Path((meeting_id, speaker_id)): Path<(MeetingId, SpeakerId)>,
    Json(body): Json<PatchSpeakerBody>,
) -> Result<Json<Meeting>, AppError> {
    Ok(Json(
        state
            .meetings()
            .patch_speaker_label(&meeting_id, &speaker_id, body.label)
            .await?,
    ))
}

/// GET /api/meetings/:id/segments
///
/// Cache validated capture snapshots before acknowledging them. Unavailable
/// capture is not evidence of an empty meeting; a retained copy remains usable.
pub async fn list_segments(
    State(state): State<Arc<AppState>>,
    Path(meeting_id): Path<MeetingId>,
) -> Result<(HeaderMap, Json<Vec<TranscriptSegment>>), AppError> {
    let RefreshedTranscript {
        segments,
        source,
        refresh,
    } = state.refreshed_transcript(&meeting_id).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-bruhs-transcript-source",
        HeaderValue::from_static(source.as_str()),
    );
    headers.insert(
        "x-bruhs-transcript-refresh",
        HeaderValue::from_static(refresh.as_str()),
    );
    Ok((headers, Json(segments)))
}

/// DELETE /api/meetings/:id/segments/:segment_id
///
/// Removes one transcript chunk. Later capture replays of that id are ignored.
pub async fn remove_segment(
    State(state): State<Arc<AppState>>,
    Path((meeting_id, segment_id)): Path<(MeetingId, String)>,
) -> Result<StatusCode, AppError> {
    let guard = state.lock_transcript_events().await;
    state
        .meetings()
        .remove_segment(meeting_id.as_str(), &segment_id)
        .await?;
    state.emit_meeting_event(bruhs_models::MeetingEvent::SegmentRemoved {
        meeting_id: meeting_id.as_str().to_owned(),
        segment_id,
    });
    drop(guard);
    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/meetings/:id/segment-removals
pub async fn list_segment_removals(
    State(state): State<Arc<AppState>>,
    Path(meeting_id): Path<MeetingId>,
) -> Result<Json<Vec<String>>, AppError> {
    Ok(Json(
        state
            .meetings()
            .removed_segment_ids(meeting_id.as_str())
            .await?,
    ))
}

impl From<TranscriptError> for AppError {
    fn from(error: TranscriptError) -> Self {
        match error {
            TranscriptError::MeetingNotFound => AppError::NotFound(error.to_string()),
            TranscriptError::Unavailable(_) => AppError::Unavailable(error.to_string()),
            TranscriptError::Store(store) => store.into(),
            _ => AppError::internal(error),
        }
    }
}

/// POST /api/meetings/:id/chat
///
/// Idempotent: if the meeting already has a `thread_id` that resolves to a
/// live thread, returns that thread. Otherwise creates a new thread via
/// `create_thread_for_meeting` and links it to the meeting.
pub async fn create_or_get_chat(
    State(state): State<Arc<AppState>>,
    Path(meeting_id): Path<MeetingId>,
) -> Result<Json<Thread>, AppError> {
    let meeting = state
        .meetings()
        .get_meeting(meeting_id.as_str())
        .await?
        .ok_or_else(|| meeting_not_found(&meeting_id))?;

    let linked = meeting
        .thread_id
        .as_deref()
        .and_then(|id| ThreadId::try_from(id).ok());
    if let Some(thread_id) = linked {
        if let Some(thread) = state.thread(&thread_id).await {
            return Ok(Json(thread));
        }
        // thread_id points at a stale/deleted thread — fall through and create a fresh one.
    }

    Ok(Json(state.create_thread_for_meeting(&meeting_id).await?))
}

impl From<CreateThreadError> for AppError {
    fn from(error: CreateThreadError) -> Self {
        match error {
            CreateThreadError::MeetingStore(store) => store.into(),
            CreateThreadError::MeetingNotFound(_) => AppError::NotFound(error.to_string()),
            _ => AppError::internal(error),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PatchMeetingSkipObservationsBody {
    pub skip: bool,
}

/// PATCH /api/meetings/:id/skip_observations
pub async fn patch_meeting_skip_observations(
    State(state): State<Arc<AppState>>,
    Path(id): Path<MeetingId>,
    Json(body): Json<PatchMeetingSkipObservationsBody>,
) -> Result<Json<Meeting>, AppError> {
    Ok(Json(
        state
            .meetings()
            .patch_meeting_skip_observations(&id, body.skip)
            .await?,
    ))
}

/// DELETE /api/meetings/:id. The desktop's Delete meeting: the meeting, its
/// transcript and the person observations derived from it leave in one
/// commit (PEOPLE-14). Audio the capture daemon kept is not touched.
pub async fn delete_meeting(
    State(state): State<Arc<AppState>>,
    Path(id): Path<MeetingId>,
) -> Result<StatusCode, AppError> {
    delete_record(&state, id, None).await
}
async fn delete_record(
    state: &AppState,
    id: MeetingId,
    expected: Option<MeetingDeletion>,
) -> Result<StatusCode, AppError> {
    let _guard = state.lock_transcript_events().await;
    match state
        .meetings()
        .delete_matching_meeting(&id, expected)
        .await?
    {
        Some(dropped) => {
            // Contact caches refetch only when some observations went; a
            // meeting with none announces nothing.
            if dropped > 0 {
                state.emit_meeting_event(bruhs_models::MeetingEvent::PeopleUpdated);
            }
            Ok(StatusCode::NO_CONTENT)
        }
        None => Err(meeting_not_found(&id)),
    }
}

/// POST /api/meetings/:meeting_id/speakers/:speaker_id/link/:person_id
///
/// Phase 3d: manually link a speaker entry to an existing PersonProfile.
/// Updates the Speaker entry's label to the person's display_name and sets
/// person_id. Emits `PeopleUpdated` so the web refetches people + meeting.
pub async fn link_speaker(
    State(state): State<Arc<AppState>>,
    Path((meeting_id, speaker_id, person_id)): Path<(MeetingId, SpeakerId, PersonId)>,
) -> Result<Json<Meeting>, AppError> {
    let updated = state
        .meetings()
        .link_speaker_to_person(&meeting_id, &speaker_id, &person_id)
        .await?;

    // Emit PeopleUpdated so the web refetches both the meeting and the
    // people list — the linked speaker now appears under a named profile.
    state.emit_meeting_event(bruhs_models::MeetingEvent::PeopleUpdated);

    Ok(Json(updated))
}

#[cfg(test)]
mod tests;
