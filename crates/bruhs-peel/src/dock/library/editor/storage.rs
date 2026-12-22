use super::*;
use crate::dock::workspace_edit::{self, encode, object, Fields};
use bruhs_os::state_file::{reject_non_file, SaveError};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::value::RawValue;
use std::{collections::HashSet, fs};

mod relationship;
mod removal;
mod revision;
mod targets;

fn array(value: Option<&RawValue>) -> Result<Vec<&RawValue>, SaveError> {
    value
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|_| SaveError::Conflict)
}

fn document_edit(
    record: &RawValue,
    before: &KnowledgeDocument,
    next: &KnowledgeDocument,
) -> Result<Box<RawValue>, SaveError> {
    if before.created_at_ms != next.created_at_ms
        || before.attachments != next.attachments
        || before.links != next.links
        || before.citations != next.citations
    {
        return Err(SaveError::Conflict);
    }
    write_document(record, before, next, None)
}

fn write_document(
    record: &RawValue,
    before: &KnowledgeDocument,
    next: &KnowledgeDocument,
    metadata: Option<(&RawValue, &RawValue)>,
) -> Result<Box<RawValue>, SaveError> {
    let mut fields = object(record.get())?;
    let title = encode(&next.title)?;
    let body = encode(&next.body_markdown)?;
    let tags = encode(&next.tags)?;
    let updated = encode(&next.updated_at_ms)?;
    fields.insert("title".into(), &title);
    fields.insert("body_markdown".into(), &body);
    fields.insert("tags".into(), &tags);
    fields.insert("updated_at_ms".into(), &updated);
    let versions;
    if next.versions != before.versions {
        let (head, retained) = next.versions.split_first().ok_or(SaveError::Conflict)?;
        if !before.versions.starts_with(retained)
            || head.title != before.title
            || head.body_markdown != before.body_markdown
            || head.tags != before.tags
            || head.recorded_at_ms != before.updated_at_ms
            || head.links != before.links
            || head.citations != before.citations
        {
            return Err(SaveError::Conflict);
        }
        let checkpoint = encode(head)?;
        let mut snapshot = object(checkpoint.get())?;
        for field in ["links", "citations"] {
            if let Some(value) = fields.get(field) {
                snapshot.insert(field.into(), value);
            }
        }
        let checkpoint = encode(&snapshot)?;
        let mut history = array(fields.get("versions").copied())?;
        history.truncate(retained.len());
        history.insert(0, &checkpoint);
        versions = encode(&history)?;
        fields.insert("versions".into(), &versions);
    }
    if let Some((links, citations)) = metadata {
        fields.insert("links".into(), links);
        fields.insert("citations".into(), citations);
    }
    encode(&fields)
}

fn source_edit(
    record: &RawValue,
    before: &SourceClip,
    next: &SourceClip,
) -> Result<Box<RawValue>, SaveError> {
    if next.captured_at_ms != before.captured_at_ms {
        return Err(SaveError::Conflict);
    }
    let mut fields = object(record.get())?;
    let updated = encode(next)?;
    fields.extend(object(updated.get())?);
    encode(&fields)
}

fn upsert<T: Serialize + DeserializeOwned + Eq>(
    current: Option<&RawValue>,
    original: Option<&T>,
    next: &T,
    id: impl Fn(&T) -> &str,
    edit: impl FnOnce(&RawValue, &T, &T) -> Result<Box<RawValue>, SaveError>,
) -> Result<Box<RawValue>, SaveError> {
    let target = id(next);
    if target.trim().is_empty() || original.is_some_and(|old| id(old) != target) {
        return Err(SaveError::Conflict);
    }
    let mut rows = array(current)?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut found = None;
    for (index, row) in rows.iter().enumerate() {
        if !row.get().starts_with('{') {
            return Err(SaveError::Conflict);
        }
        let record: T = serde_json::from_str(row.get()).map_err(|_| SaveError::Conflict)?;
        let key = id(&record);
        if key.trim().is_empty() || !seen.insert(key.to_owned()) {
            return Err(SaveError::Conflict);
        }
        if key == target {
            if Some(&record) != original {
                return Err(SaveError::Conflict);
            }
            found = Some(index);
        }
    }
    let changed;
    match (found, original) {
        (None, None) => {
            changed = encode(next)?;
            rows.insert(0, &changed);
        }
        (Some(index), Some(old)) => {
            changed = edit(rows[index], old, next)?;
            rows[index] = &changed;
        }
        _ => return Err(SaveError::Conflict),
    }
    encode(&rows)
}

pub(super) fn link_targets(
    path: &Path,
    current: &str,
) -> Result<Vec<bruhs_models::KnowledgeLink>, SaveError> {
    reject_non_file(path).map_err(|_| SaveError::Conflict)?;
    let json = fs::read_to_string(path).map_err(|_| SaveError::Conflict)?;
    targets::candidates(&object(&json)?, current)
}

fn patch(bytes: &[u8], change: &Change) -> Result<Vec<u8>, SaveError> {
    let mut fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
    if fields
        .get("threads")
        .is_some_and(|threads| !threads.get().starts_with('['))
    {
        return Err(SaveError::Conflict);
    }
    if let Change::Document {
        original: None,
        next,
    } = change
    {
        for link in &next.links {
            targets::check_project(&fields, link)?;
        }
    }
    let (name, rows) = match change {
        Change::Relationship { before, next } => {
            return relationship::patch(&fields, before.as_deref(), next)
        }
        Change::Delete { original, now } => return removal::patch(&fields, original, *now),
        Change::Revise {
            original,
            revision,
            now,
        } => (
            "knowledge_documents",
            upsert(
                fields.get("knowledge_documents").copied(),
                Some(original.as_ref()),
                original.as_ref(),
                |document| &document.id,
                |record, before, _| revision::apply(&fields, record, before, revision, *now),
            )?,
        ),
        Change::Document { original, next } => (
            "knowledge_documents",
            upsert(
                fields.get("knowledge_documents").copied(),
                original.as_deref(),
                next,
                |document| &document.id,
                document_edit,
            )?,
        ),
        Change::Source { original, next } => (
            "source_clips",
            upsert(
                fields.get("source_clips").copied(),
                original.as_deref(),
                next,
                |source| &source.id,
                source_edit,
            )?,
        ),
    };
    fields.insert(name.into(), &rows);
    serde_json::to_vec(&fields).map_err(|_| SaveError::from("Could not encode the workspace."))
}

#[cfg(test)]
pub(super) fn save(path: &Path, change: Change) -> Result<(), SaveError> {
    persist(path, change, None)
}

pub(super) fn persist(
    path: &Path,
    change: Change,
    files: Option<&dyn KnowledgeStorage>,
) -> Result<(), SaveError> {
    commit(path, &change, files, &mut false)
}

pub(super) fn attach(
    path: &Path,
    original: Arc<KnowledgeDocument>,
    files: &dyn KnowledgeStorage,
    paths: Vec<PathBuf>,
) -> Result<(), &'static str> {
    let mut added = Vec::new();
    let mut publishing = false;
    let result = (|| {
        let mut attachments = Vec::new();
        for source in paths {
            let meta = files.store(&source)?;
            added.push(meta.id.clone());
            attachments.push(meta);
        }
        let change = Change::Revise {
            original,
            revision: Revision::Attach(attachments),
            now: EpochMs::now().as_millis(),
        };
        commit(path, &change, None, &mut publishing).map_err(save_message)
    })();
    if result.is_err() && !publishing && !added.is_empty() {
        files.remove(&added);
    }
    result
}

fn commit(
    path: &Path,
    change: &Change,
    files: Option<&dyn KnowledgeStorage>,
    publishing: &mut bool,
) -> Result<(), SaveError> {
    workspace_edit::commit(
        path,
        |bytes| patch(bytes, change),
        publishing,
        || {
            if let (
                Some(store),
                Change::Delete {
                    original: Original::Document(doc),
                    ..
                },
            ) = (files, change)
            {
                let ids = doc
                    .attachments
                    .iter()
                    .map(|file| file.id.clone())
                    .collect::<Vec<_>>();
                if !ids.is_empty() {
                    store.remove(&ids);
                }
            }
        },
    )
}

#[cfg(test)]
mod tests;
