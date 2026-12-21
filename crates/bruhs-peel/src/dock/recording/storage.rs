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
                if previous.id != saved.id || previous.started_at_ms != saved.started_at_ms {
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
