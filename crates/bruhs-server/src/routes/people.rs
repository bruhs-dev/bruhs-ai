use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use bruhs_core::meetings::PersonInsert;
use bruhs_core::AppState;
use bruhs_models::ids::PersonId;
use bruhs_models::{MeetingEvent, PersonAliasesBody, PersonDeletion, PersonProfile, PersonUnmerge};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::AppError;

#[derive(Deserialize)]
pub struct PatchPersonTrackedBody {
    pub tracked: bool,
}

#[derive(Deserialize)]
pub struct RenamePersonBody {
    pub display_name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveMergesRequest {
    pub ids: Vec<String>,
}

/// POST /api/people/resolve-merges — read-only, bounded reconciliation lookup.
pub async fn resolve_merges(
    State(state): State<Arc<AppState>>,
    Json(body): Json<ResolveMergesRequest>,
) -> Result<Json<Vec<bruhs_models::PersonMergeResolution>>, AppError> {
    Ok(Json(
        state.meetings().resolve_person_merges(&body.ids).await?,
    ))
}

#[derive(Deserialize, Serialize)]
pub struct CreatePersonRequest {
    pub id: String,
    pub display_name: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// GET /api/people
pub async fn list_people(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PersonProfile>>, AppError> {
    Ok(Json(state.meetings().list_people().await?))
}

/// POST /api/people — create a manual contact with a client-generated id.
/// 201 with the new contact, or 200 with the one already saved under that
/// id (a retried create). The check and the insert are one atomic store
/// operation, so two concurrent creates cannot both write.
pub async fn create_person(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreatePersonRequest>,
) -> Result<(StatusCode, Json<PersonProfile>), AppError> {
    let person = person_from_request(body)?;
    match state.meetings().insert_person_if_absent(person).await? {
        PersonInsert::Existing(existing) => Ok((StatusCode::OK, Json(existing))),
        PersonInsert::Created(saved) => {
            emit_person_changed(&state, &saved);
            Ok((StatusCode::CREATED, Json(saved)))
        }
    }
}

fn person_from_request(body: CreatePersonRequest) -> Result<PersonProfile, AppError> {
    let name = body.display_name.trim();
    if body.id.trim().is_empty() || name.is_empty() {
        return Err(AppError::BadRequest(
            "id and display_name must not be empty".into(),
        ));
    }
    let id = PersonId::try_from(body.id).map_err(|e| AppError::BadRequest(format!("id: {e}")))?;
    let mut person = PersonProfile::new(name);
    person.id = id.into_inner();
    person.created_at = body.created_at;
    person.updated_at = body.updated_at;
    Ok(person)
}

fn emit_person_changed(state: &AppState, person: &PersonProfile) {
    state.emit_meeting_event(MeetingEvent::PersonChanged {
        person_id: person.id.clone(),
        updated_at: person.updated_at,
    });
}

fn person_not_found(id: &PersonId) -> AppError {
    AppError::NotFound(format!("person not found: {id}"))
}

/// PATCH /api/people/:id/tracked
pub async fn patch_person_tracked(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
    Json(body): Json<PatchPersonTrackedBody>,
) -> Result<Json<PersonProfile>, AppError> {
    let person = state
        .meetings()
        .patch_person_tracked(&id, body.tracked)
        .await?;
    emit_person_changed(&state, &person);
    Ok(Json(person))
}

/// PATCH /api/people/:id/rename — rename a profile's display_name.
/// Body: `{ "display_name": "New Name" }`.
/// Emits a versioned single-contact invalidation on success.
pub async fn rename_person(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
    Json(body): Json<RenamePersonBody>,
) -> Result<Json<PersonProfile>, AppError> {
    let person = state
        .meetings()
        .rename_person(&id, body.display_name)
        .await?;
    emit_person_changed(&state, &person);
    Ok(Json(person))
}

/// POST /api/people/:id/enroll — accept a WAV body, forward to the capture
/// daemon to extract a voice embedding, upsert it on the PersonProfile, and
/// emit a versioned single-contact invalidation. The id is a validated
/// [`PersonId`] (pushed to the daemon as one path segment), and an unknown
/// person is a 404 before the daemon is called.
pub async fn enroll_voice(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
    body: Bytes,
) -> Result<Json<PersonProfile>, AppError> {
    if state.meetings().get_person(id.as_str()).await?.is_none() {
        return Err(person_not_found(&id));
    }
    let embedding = bruhs_core::capture_client::enroll_voice(id.as_str(), body.to_vec())
        .await
        .map_err(|e| AppError::bad_gateway(format!("capture daemon enroll failed: {e}"), e))?;
    let updated = state
        .meetings()
        .upsert_voice_embedding(&id, embedding)
        .await?;
    emit_person_changed(&state, &updated);
    Ok(Json(updated))
}

/// DELETE /api/people/:id — delete a contact (PEOPLE-10). Its observations
/// and aliases go with it; meeting speakers and action items stay, unlinked.
/// The reply lists what was unlinked; the server keeps an archive for undo.
pub async fn delete_person(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
) -> Result<Json<PersonDeletion>, AppError> {
    let deletion = state.meetings().delete_person(&id).await?;
    state.emit_meeting_event(MeetingEvent::PersonDeleted {
        person_id: deletion.person.id.clone(),
    });
    Ok(Json(deletion))
}

/// POST /api/people/:id/restore — undo a delete (PEOPLE-09): the contact
/// returns with a new version and its still unlinked meeting links.
pub async fn restore_person(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
) -> Result<Json<PersonProfile>, AppError> {
    let person = state.meetings().restore_person(&id).await?;
    emit_person_changed(&state, &person);
    Ok(Json(person))
}

/// POST /api/people/:id/unmerge — undo the merge of `id` into its target
/// (PEOPLE-09). Both contacts return; edits made after the merge survive.
pub async fn unmerge_person(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
) -> Result<Json<PersonUnmerge>, AppError> {
    let unmerge = state.meetings().unmerge_person(&id).await?;
    emit_person_changed(&state, &unmerge.source);
    emit_person_changed(&state, &unmerge.target);
    Ok(Json(unmerge))
}

/// PUT /api/people/:id/aliases — replace a contact's aliases (PEOPLE-04).
/// A new alias another contact answers to is a 409 with a readable message.
pub async fn set_person_aliases(
    State(state): State<Arc<AppState>>,
    Path(id): Path<PersonId>,
    Json(body): Json<PersonAliasesBody>,
) -> Result<Json<PersonProfile>, AppError> {
    let person = state
        .meetings()
        .set_person_aliases(&id, body.aliases)
        .await?;
    emit_person_changed(&state, &person);
    Ok(Json(person))
}

/// POST /api/people/:source_id/merge_into/:target_id — absorb source into target.
/// Emits a merge-specific invalidation on success.
pub async fn merge_person_into(
    State(state): State<Arc<AppState>>,
    Path((source_id, target_id)): Path<(PersonId, PersonId)>,
) -> Result<Json<PersonProfile>, AppError> {
    let merged = state
        .meetings()
        .merge_person_into(&source_id, &target_id)
        .await?;
    state.emit_meeting_event(MeetingEvent::PersonMerged {
        source_id: source_id.into_inner(),
    });
    Ok(Json(merged))
}

#[cfg(test)]
mod tests;
