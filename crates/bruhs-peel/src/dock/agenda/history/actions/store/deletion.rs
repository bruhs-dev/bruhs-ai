use super::*;
use bruhs_models::{MeetingFolder, MeetingFolderItem};

fn erase(cache: &RawValue, id: &str) -> Result<Box<RawValue>, SaveError> {
    let mut data = object(cache.get())?;
    let mut replaced = Vec::new();
    for slot in ["records", "transcripts", "fragments"] {
        if let Some(raw) = data.get(slot) {
            let mut fields = object(raw.get())?;
            if fields.remove(id).is_some() {
                replaced.push((slot, encode(&fields)?));
            }
        }
    }
    for (slot, raw) in &replaced {
        data.insert((*slot).to_owned(), raw);
    }
    encode(&data)
}

fn remove_derived(cache: &RawValue, id: &str) -> Result<Box<RawValue>, SaveError> {
    let mut data = object(cache.get())?;
    let Some(records) = data.get("records") else {
        return encode(&data);
    };
    let mut people: Vec<Box<RawValue>> =
        serde_json::from_str(records.get()).map_err(|_| SaveError::Conflict)?;
    for entry in &mut people {
        let mut person = object(entry.get())?;
        let Some(list) = person.get("observations") else {
            continue;
        };
        let observations: Vec<&RawValue> =
            serde_json::from_str(list.get()).map_err(|_| SaveError::Conflict)?;
        let mut kept = Vec::new();
        for raw in &observations {
            let observation = object(raw.get())?;
            let source = observation
                .get("at_meeting_id")
                .ok_or(SaveError::Conflict)?;
            let source: String =
                serde_json::from_str(source.get()).map_err(|_| SaveError::Conflict)?;
            if source != id {
                kept.push(*raw);
            }
        }
        if kept.len() != observations.len() {
            let list = encode(&kept)?;
            person.insert("observations".into(), &list);
            *entry = encode(&person)?;
        }
    }
    let records = encode(&people)?;
    data.insert("records".into(), &records);
    encode(&data)
}

fn removed(
    data: &[u8],
    record: &Record,
    folders: &[MeetingFolder],
    next: &[MeetingFolder],
) -> Result<Vec<u8>, SaveError> {
    let mut root = guard(data, record)?;
    let source = root.get("meeting_folders").copied();
    let current: Vec<MeetingFolder> = source
        .map(|value| serde_json::from_str(value.get()))
        .transpose()
        .map_err(|_| SaveError::Conflict)?
        .unwrap_or_default();
    if current != folders {
        return Err(SaveError::Conflict);
    }
    let encoded;
    let links;
    if next != folders {
        encoded = crate::workspace_copy::folders::encode(source, next)
            .map_err(|_| SaveError::Conflict)?;
        links = serde_json::from_slice::<&RawValue>(&encoded).map_err(|_| SaveError::Conflict)?;
        root.insert("meeting_folders".into(), links);
    }
    let cache = erase(
        root.get("meeting_cache").ok_or(SaveError::Conflict)?,
        &record.id,
    )?;
    root.insert("meeting_cache".into(), &cache);
    let people;
    if let Some(raw) = root.get("people_cache") {
        people = remove_derived(raw, &record.id)?;
        root.insert("people_cache".into(), &people);
    }
    serde_json::to_vec(&root).map_err(|_| SaveError::Conflict)
}

pub(in crate::dock::agenda::history::actions) fn remove(
    path: &Path,
    host: &dyn Host,
    record: &Record,
    folders: Arc<Vec<MeetingFolder>>,
) -> Result<Arc<Vec<MeetingFolder>>, &'static str> {
    if record.status == MeetingStatus::Live
        || record.checkpoint != Ok(None)
        || bruhs_models::logic::meeting_actions::validate_meeting(&record.source).is_err()
    {
        return Err(STALE);
    }
    let mut next = (*folders).clone();
    bruhs_models::forget_folder_item(&mut next, &MeetingFolderItem::Meeting(record.id.clone()));
    let patch = |data: &[u8]| removed(data, record, &folders, &next);
    patch(&bytes(path)?).map_err(|_| {
        "The recording or its folders changed. Reopen the workspace before deleting."
    })?;
    host.delete_recording(&record.source)?;
    commit(path,patch,&mut false,||{}).map_err(|_|"The server deleted the meeting. The saved workspace changed, so its local copy could not be cleared.")?;
    Ok(Arc::new(next))
}
