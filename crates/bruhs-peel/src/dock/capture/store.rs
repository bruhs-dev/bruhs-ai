use super::*;
use crate::dock::workspace_edit::{self, encode, object, Fields};
use bruhs_models::{
    InboxConversation, InboxParticipant, InboxSource, KnowledgeDocument, PersonProfile, Priority,
    Uuid, WorkItemStatus,
};
use bruhs_os::state_file::SaveError;
use bruhs_ui::calendar as cal;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::value::RawValue;
use std::{collections::HashSet, path::Path};

fn insert<T: Serialize + DeserializeOwned>(
    fields: &Fields<'_>,
    name: &str,
    value: &T,
    id: impl Fn(&T) -> &str,
    first: bool,
) -> Result<Box<RawValue>, SaveError> {
    let mut rows: Vec<&RawValue> = fields
        .get(name)
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|_| SaveError::Conflict)?
        .unwrap_or_default();
    let mut ids = HashSet::from([id(value).to_owned()]);
    for row in &rows {
        if !row.get().starts_with('{') {
            return Err(SaveError::Conflict);
        }
        let old: T = serde_json::from_str(row.get()).map_err(|_| SaveError::Conflict)?;
        let key = id(&old);
        if key.trim().is_empty() || !ids.insert(key.to_owned()) {
            return Err(SaveError::Conflict);
        }
    }
    let next = encode(value)?;
    rows.insert(if first { 0 } else { rows.len() }, &next);
    encode(&rows)
}

pub(in crate::dock) fn contact(
    fields: &Fields<'_>,
    person: &PersonProfile,
) -> Result<Box<RawValue>, SaveError> {
    let mut cache = fields
        .get("people_cache")
        .map(|raw| object(raw.get()))
        .transpose()?
        .unwrap_or_default();
    if let Some(archives) = cache.get("merge_archives") {
        if object(archives.get())?.contains_key(&person.id) {
            return Err(SaveError::Conflict);
        }
    }
    let records = insert(&cache, "records", person, |p| &p.id, false)?;
    let mut pending: Vec<String> = cache
        .get("pending_creates")
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|_| SaveError::Conflict)?
        .unwrap_or_default();
    if pending.contains(&person.id) {
        return Err(SaveError::Conflict);
    }
    pending.push(person.id.clone());
    let pending = encode(&pending)?;
    cache.insert("records".into(), &records);
    cache.insert("pending_creates".into(), &pending);
    encode(&cache)
}

fn event(record: &CaptureRecord, id: String) -> Appointment {
    let start = cal::default_event_start(cal::now());
    let start_ms = cal::instant_from_wall_clock(start, cal::local_offset_minutes_east);
    let end_ms = start_ms + 3_600_000;
    let time = |ms, fallback| {
        cal::wall_clock_from_instant(ms, cal::local_offset_minutes_east)
            .unwrap_or(fallback)
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
    };
    Appointment {
        id,
        title: record.title.clone(),
        start_at: time(start_ms, start),
        end_at: time(end_ms, start + cal::Span::hours(1)),
        start_at_ms: Some(start_ms),
        end_at_ms: Some(end_ms),
        color: Some("persimmon".into()),
        notes: (!record.body.is_empty()).then(|| record.body.clone()),
        all_day: false,
    }
}

fn commit(
    path: &Path,
    record: CaptureRecord,
    key: &str,
    target: impl Fn(&Fields<'_>) -> Result<Box<RawValue>, SaveError>,
) -> Result<(), SaveError> {
    workspace_edit::commit(
        path,
        |bytes| {
            let mut fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
            if fields
                .get("threads")
                .is_some_and(|v| !v.get().starts_with('['))
            {
                return Err(SaveError::Conflict);
            }
            let rows = target(&fields)?;
            let captures = insert(&fields, "captures", &record, |c| &c.id, true)?;
            fields.insert(key.into(), &rows);
            fields.insert("captures".into(), &captures);
            serde_json::to_vec(&fields).map_err(|_| SaveError::from("Could not encode workspace."))
        },
        &mut false,
        || {},
    )
}

fn create(path: &Path, record: CaptureRecord) -> Result<Receipt, SaveError> {
    let kind = record.kind;
    let id = || Uuid::new_v4().to_string();
    match kind {
        Kind::Task => {
            let task = Task {
                id: id(),
                title: record.title.clone(),
                description: (!record.body.is_empty()).then(|| record.body.clone()),
                project_id: None,
                status: WorkItemStatus::Backlog.as_str().into(),
                priority: Priority::None.as_str().into(),
                due_date: None,
                source: None,
                planning: Default::default(),
                updated_at: EpochMs::now(),
            };
            commit(path, record.with_target(&task.id), "work_items", |fields| {
                insert(fields, "work_items", &task, |t| &t.id, false)
            })?;
            return Ok(Receipt::Task(Arc::new(task)));
        }
        Kind::Event => {
            let appointment = event(&record, id());
            commit(
                path,
                record.with_target(&appointment.id),
                "calendar_events",
                |fields| insert(fields, "calendar_events", &appointment, |e| &e.id, false),
            )?;
            return Ok(Receipt::Event(appointment));
        }
        Kind::Note => {
            let note = KnowledgeDocument::new(&record.title, &record.body, record.created_at_ms);
            commit(
                path,
                record.with_target(&note.id),
                "knowledge_documents",
                |fields| insert(fields, "knowledge_documents", &note, |n| &n.id, true),
            )?;
        }
        Kind::Contact => {
            let mut person = PersonProfile::new(&record.title);
            person.created_at = record.created_at_ms;
            person.updated_at = record.updated_at_ms;
            commit(
                path,
                record.with_target(&person.id),
                "people_cache",
                |fields| contact(fields, &person),
            )?;
        }
        Kind::MessageDraft => {
            let mut draft = InboxConversation::new(
                InboxSource::Import,
                &record.title,
                vec![InboxParticipant {
                    id: id(),
                    display_name: "Recipient".into(),
                    address: String::new(),
                    person_id: None,
                }],
                record.created_at_ms,
            );
            draft.upsert_draft(record.body.clone(), record.updated_at_ms);
            commit(
                path,
                record.with_target(&draft.id),
                "inbox_conversations",
                |fields| insert(fields, "inbox_conversations", &draft, |d| &d.id, true),
            )?;
        }
    }
    Ok(Receipt::Saved(kind))
}

fn update(path: &Path, old: &CaptureRecord, new: &CaptureRecord) -> Result<Receipt, SaveError> {
    let target = match old.kind {
        Kind::Note => "knowledge_documents",
        Kind::MessageDraft => "inbox_conversations",
        _ => return Err(SaveError::Conflict),
    };
    if old.kind != new.kind || old.target_id.is_some() || old.id.trim().is_empty() {
        return Err(SaveError::Conflict);
    }
    workspace_edit::commit(
        path,
        |bytes| {
            let mut fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
            if fields
                .get("threads")
                .is_some_and(|v| !v.get().starts_with('['))
            {
                return Err(SaveError::Conflict);
            }
            let rows = |field: &str| -> Result<Vec<&RawValue>, SaveError> {
                Ok(fields
                    .get(field)
                    .map(|v| serde_json::from_str(v.get()))
                    .transpose()
                    .map_err(|_| SaveError::Conflict)?
                    .unwrap_or_default())
            };
            for item in rows(target)? {
                let row = object(item.get())?;
                let id: &str =
                    serde_json::from_str(row.get("id").ok_or(SaveError::Conflict)?.get())
                        .map_err(|_| SaveError::Conflict)?;
                if id == old.id {
                    return Err(SaveError::Conflict);
                }
            }
            let mut captures = rows("captures")?;
            let mut ids = HashSet::new();
            let mut index = None;
            for (i, value) in captures.iter().enumerate() {
                let current: CaptureRecord =
                    serde_json::from_str(value.get()).map_err(|_| SaveError::Conflict)?;
                if current.id.trim().is_empty() || !ids.insert(current.id.clone()) {
                    return Err(SaveError::Conflict);
                }
                if current.id == old.id {
                    if &current != old {
                        return Err(SaveError::Conflict);
                    }
                    index = Some(i);
                }
            }
            let i = index.ok_or(SaveError::Conflict)?;
            let mut record = object(captures[i].get())?;
            let title = encode(&new.title)?;
            let body = encode(&new.body)?;
            let updated = encode(&new.updated_at_ms)?;
            record.insert("title".into(), &title);
            record.insert("body".into(), &body);
            record.insert("updated_at_ms".into(), &updated);
            let record = encode(&record)?;
            captures[i] = &record;
            let captures = encode(&captures)?;
            fields.insert("captures".into(), &captures);
            serde_json::to_vec(&fields).map_err(|_| SaveError::from("Could not encode workspace."))
        },
        &mut false,
        || {},
    )?;
    Ok(Receipt::Revised)
}

pub(super) fn save(
    path: &Path,
    record: CaptureRecord,
    original: Option<&CaptureRecord>,
) -> Result<Receipt, &'static str> {
    let result = match original {
        Some(previous) => update(path, previous, &record),
        None => create(path, record),
    };
    result.map_err(|e| match e {
        SaveError::Conflict if original.is_some() => {
            "This capture changed. Copy your edits before reopening it."
        }
        SaveError::Conflict => "Couldn’t read this workspace. Check the saved records and retry.",
        SaveError::Busy => "The workspace is busy. Try again in a moment.",
        SaveError::Io(_) => "Couldn’t save the capture. Check the workspace and try again.",
    })
}
