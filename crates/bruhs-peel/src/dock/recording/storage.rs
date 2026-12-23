use super::super::workspace_edit::{commit, encode, object};
use bruhs_models::{Meeting, MeetingStatus};
use bruhs_os::state_file::SaveError;
use std::path::Path;

pub(super) fn save(path: &Path, meeting: &Meeting) -> Result<(), SaveError> {
    let mut saved = meeting.clone();
    saved.audio_path = None;
    let record = encode(&saved)?;
    commit(
        path,
        |bytes| {
            let mut root = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
            let mut cache = object(
                root.get("meeting_cache")
                    .map_or(r#"{"records":{},"transcripts":{}}"#, |s| s.get()),
            )?;
            let mut records = object(cache.get("records").ok_or(SaveError::Conflict)?.get())?;
            object(cache.get("transcripts").ok_or(SaveError::Conflict)?.get())?;
            let mut updated;
            let merged;
            let value = if let Some(raw) = records.get(&saved.id) {
                let previous: Meeting =
                    serde_json::from_str(raw.get()).map_err(|_| SaveError::Conflict)?;
                if previous.id != saved.id
                    || previous.started_at_ms != saved.started_at_ms
                    || previous.calendar_event_id != saved.calendar_event_id
                {
                    return Err(SaveError::Conflict);
                }
                if previous.status != MeetingStatus::Live {
                    return Ok(bytes.to_vec());
                }
                updated = object(raw.get())?;
                let fields = object(record.get())?;
                for key in ["status", "ended_at_ms", "updated_at"] {
                    updated.insert(key.to_owned(), fields[key]);
                }
                merged = encode(&updated)?;
                &merged
            } else {
                &record
            };
            records.insert(saved.id.clone(), value);
            let stored = encode(&records)?;
            cache.insert("records".into(), &stored);
            let current = encode(&cache)?;
            root.insert("meeting_cache".into(), &current);
            serde_json::to_vec(&root).map_err(|_| SaveError::Conflict)
        },
        &mut false,
        || {},
    )
}

pub(super) fn matches_event(
    path: &Path,
    event: &bruhs_ui::calendar::PersistedCalendarEvent,
    prefs: &bruhs_models::MeetingPrefs,
) -> bool {
    use bruhs_ui::calendar::PersistedCalendarEvent;
    if bruhs_os::state_file::reject_non_file(path).is_err()
        || bruhs_models::ids::validate_id(&event.id).is_err()
    {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(root) = object(&text) else {
        return false;
    };
    let Some(saved) = root
        .get("meeting_prefs")
        .and_then(|raw| serde_json::from_str::<bruhs_models::MeetingPrefs>(raw.get()).ok())
    else {
        return false;
    };
    if &saved != prefs {
        return false;
    }
    let Some(events) = root
        .get("calendar_events")
        .and_then(|raw| serde_json::from_str::<Vec<PersistedCalendarEvent>>(raw.get()).ok())
    else {
        return false;
    };
    let mut found = events.iter().filter(|item| item.id == event.id);
    let Some(current) = found.next() else {
        return false;
    };
    found.next().is_none()
        && current.title == event.title
        && current.notes == event.notes
        && current.color == event.color
        && current.all_day == event.all_day
        && current.start_at == event.start_at
        && current.end_at == event.end_at
        && current.start_at_ms == event.start_at_ms
        && current.end_at_ms == event.end_at_ms
}
