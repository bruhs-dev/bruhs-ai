use super::{
    json::build_object,
    keys::{
        self, ACTIVE_THREAD_ID, ARCHIVED_THREAD, ARCHIVED_THREADS, ID, MESSAGES, PEEL, THREADS,
    },
    FieldEdit, Object, ObjectEdit, Patch, StoreError,
};
use crate::EpochMs;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::{BTreeSet, HashMap};

/// Which list holds a thread record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    /// `threads[]`.
    Active,
    /// `archived_threads[].thread`.
    Archived,
}

/// A thread record of a document, borrowing its text.
#[derive(Debug)]
pub struct ThreadRecord<'a> {
    /// The thread's id.
    pub id: String,
    /// Where it is.
    pub shelf: Shelf,
    /// The thread object's raw text.
    pub thread: &'a RawValue,
    /// The archived record around it, for [`Shelf::Archived`].
    pub record: Option<&'a RawValue>,
}

/// Where [`upsert_threads`] puts a thread that is not in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Insert {
    /// It must exist: a missing id is [`StoreError::MissingThread`].
    Never,
    /// Before the other active threads, as GPUI restores one.
    Front,
    /// After them, as GPUI adds a new thread.
    Back,
}

/// One thread's changes for [`upsert_threads`].
#[derive(Clone, Debug)]
pub struct ThreadUpsert {
    /// The thread's id. The edit may not change or remove it.
    pub id: String,
    /// Changes to its keys; `messages` usually as a [`super::ListEdit`] and
    /// Peel-only state under `peel`.
    pub edit: ObjectEdit,
    /// What to do when no thread has the id.
    pub insert: Insert,
}

/// A Peel checkpoint already folded into the store, listed under
/// `peel.migrated`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigratedCheckpoint {
    /// The checkpoint's file name in Peel's checkpoint folder.
    pub file: String,
    /// Lowercase hex SHA-256 of the bytes that were folded in.
    pub sha256: String,
}

#[derive(Deserialize)]
struct Identity {
    id: String,
}

struct Shelves<'a> {
    root: Object<'a>,
    active: Option<&'a RawValue>,
    archived: Option<&'a RawValue>,
    records: Vec<ThreadRecord<'a>>,
    active_len: usize,
}

impl<'a> Shelves<'a> {
    fn read(doc: &'a str) -> Result<Self, StoreError> {
        let root = Object::parse(doc)?;
        let active = present(root.get(THREADS));
        let archived = present(root.get(ARCHIVED_THREADS));
        let mut records = Vec::new();
        if let Some(active) = active {
            for thread in serde_json::from_str::<Vec<&RawValue>>(active.get())? {
                records.push(ThreadRecord {
                    id: identity(thread)?,
                    shelf: Shelf::Active,
                    thread,
                    record: None,
                });
            }
        }
        let active_len = records.len();
        if let Some(archived) = archived {
            for record in serde_json::from_str::<Vec<&RawValue>>(archived.get())? {
                let thread = Object::of(record)?
                    .get(ARCHIVED_THREAD)
                    .ok_or_else(|| StoreError::Shape(ARCHIVED_THREADS.into()))?;
                records.push(ThreadRecord {
                    id: identity(thread)?,
                    shelf: Shelf::Archived,
                    thread,
                    record: Some(record),
                });
            }
        }
        Ok(Self {
            root,
            active,
            archived,
            records,
            active_len,
        })
    }

    fn find(&self, id: &str) -> Result<Option<(usize, &ThreadRecord<'a>)>, StoreError> {
        let mut found = self
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| record.id == id);
        let first = found.next();
        if found.next().is_some() {
            return Err(StoreError::DuplicateThread(id.to_owned()));
        }
        Ok(first.map(|(index, record)| {
            let index = match record.shelf {
                Shelf::Active => index,
                Shelf::Archived => index - self.active_len,
            };
            (index, record)
        }))
    }
}

fn present(value: Option<&RawValue>) -> Option<&RawValue> {
    value.filter(|value| value.get() != "null")
}

fn identity(thread: &RawValue) -> Result<String, StoreError> {
    let Identity { id } = serde_json::from_str(thread.get())?;
    if id.is_empty() {
        return Err(StoreError::Shape(ID.into()));
    }
    Ok(id)
}

/// Every thread record, active ones first, in document order.
pub fn threads(doc: &str) -> Result<Vec<ThreadRecord<'_>>, StoreError> {
    Ok(Shelves::read(doc)?.records)
}

/// Apply each upsert to its thread wherever it is, active or archived, and
/// add the missing ones as their [`Insert`] says.
///
/// Keys an edit does not name keep their bytes; so does every other record.
/// A new thread is built from its edit with `id` first and must set
/// [`keys::THREAD_REQUIRED`]; a new or replaced message must set
/// [`keys::MESSAGE_REQUIRED`]. An id that appears twice, in the document or
/// in `upserts`, is [`StoreError::DuplicateThread`].
pub fn upsert_threads(doc: &str, upserts: &[ThreadUpsert]) -> Result<String, StoreError> {
    let shelves = Shelves::read(doc)?;
    let mut patch = Patch::new(doc);
    let mut front = Vec::new();
    let mut back = Vec::new();
    let mut named = BTreeSet::new();
    for upsert in upserts {
        if !named.insert(upsert.id.as_str()) {
            return Err(StoreError::DuplicateThread(upsert.id.clone()));
        }
        keep_id(&upsert.id, &upsert.edit)?;
        match shelves.find(&upsert.id)? {
            Some((_, record)) => {
                let thread = Object::of(record.thread)?;
                check_messages(&thread, &upsert.edit)?;
                patch.object(&thread, &upsert.edit)?;
            }
            None if upsert.insert == Insert::Never => {
                return Err(StoreError::MissingThread(upsert.id.clone()));
            }
            None => {
                let built = new_thread(&upsert.id, &upsert.edit)?;
                if upsert.insert == Insert::Front {
                    front.push(built);
                } else {
                    back.push(built);
                }
            }
        }
    }
    if !front.is_empty() || !back.is_empty() {
        let front: Vec<&str> = front.iter().map(String::as_str).collect();
        let back: Vec<&str> = back.iter().map(String::as_str).collect();
        add_active(&mut patch, &shelves, &front, &back)?;
    }
    patch.finish()
}

fn keep_id(id: &str, edit: &ObjectEdit) -> Result<(), StoreError> {
    match edit.get(ID) {
        None => Ok(()),
        Some(FieldEdit::Set(value)) if serde_json::from_str::<String>(value.get())? == id => Ok(()),
        Some(_) => Err(StoreError::Shape(ID.into())),
    }
}

fn check_messages(thread: &Object<'_>, edit: &ObjectEdit) -> Result<(), StoreError> {
    let Some(FieldEdit::List(list)) = edit.get(MESSAGES) else {
        return Ok(());
    };
    let old = match present(thread.get(MESSAGES)) {
        Some(messages) => serde_json::from_str::<Vec<&RawValue>>(messages.get())?.len(),
        None => 0,
    };
    for index in 0..list.len() {
        if let Some((item, fresh)) = list.edit_of(index) {
            if fresh || index >= old {
                required(item, keys::MESSAGE_REQUIRED, "message")?;
            }
        }
    }
    Ok(())
}

fn required(
    edit: &ObjectEdit,
    names: &[&'static str],
    what: &'static str,
) -> Result<(), StoreError> {
    match names.iter().find(|name| !edit.sets(name)) {
        Some(name) => Err(StoreError::MissingField(what, name)),
        None => Ok(()),
    }
}

fn new_thread(id: &str, edit: &ObjectEdit) -> Result<String, StoreError> {
    let mut built = ObjectEdit::new();
    built.set_value(ID, &id)?;
    for (name, change) in edit.entries() {
        if name != ID {
            built.put(name, change.clone());
        }
    }
    required(&built, keys::THREAD_REQUIRED, "thread")?;
    if let Some(FieldEdit::List(list)) = built.get(MESSAGES) {
        for index in 0..list.len() {
            if let Some((item, _)) = list.edit_of(index) {
                required(item, keys::MESSAGE_REQUIRED, "message")?;
            }
        }
    }
    build_object(&built)
}

fn add_active<'a>(
    patch: &mut Patch<'a>,
    shelves: &Shelves<'a>,
    front: &[&str],
    back: &[&str],
) -> Result<(), StoreError> {
    if let Some(active) = shelves.active {
        return patch.splice(active, &[], front, back);
    }
    let all: Vec<&str> = front.iter().chain(back).copied().collect();
    let mut edit = ObjectEdit::new();
    edit.set(
        THREADS,
        RawValue::from_string(format!("[{}]", all.join(",")))?,
    );
    patch.object(&shelves.root, &edit)
}

/// Remove thread `id` from either shelf and every reference to it: the maps
/// in [`keys::THREAD_KEYED`] (including `thread_origins` entries whose parent
/// it was), `task_thread_view` when it shows the thread, and
/// `active_thread_id`, which becomes `null`, as GPUI's delete does.
///
/// A missing thread is not an error, so a retried delete still prunes; a
/// document with nothing to remove comes back unchanged.
pub fn remove_thread(doc: &str, id: &str) -> Result<String, StoreError> {
    let shelves = Shelves::read(doc)?;
    let mut patch = Patch::new(doc);
    if let Some((index, record)) = shelves.find(id)? {
        let (array, index) = match record.shelf {
            Shelf::Active => (shelves.active, index),
            Shelf::Archived => (shelves.archived, index),
        };
        let array = array.ok_or_else(|| StoreError::Shape(THREADS.into()))?;
        patch.splice(array, &[index], &[], &[])?;
    }
    let mut prune = ObjectEdit::new();
    for name in keys::THREAD_KEYED {
        prune_keyed(&shelves.root, name, id, &mut prune)?;
    }
    if let Some(view) = present(shelves.root.get("task_thread_view")) {
        #[derive(Deserialize)]
        struct View {
            thread_id: String,
        }
        if serde_json::from_str::<View>(view.get()).is_ok_and(|view| view.thread_id == id) {
            prune.remove("task_thread_view");
        }
    }
    clear_active(&shelves.root, id, &mut prune)?;
    patch.object(&shelves.root, &prune)?;
    patch.finish()
}

fn prune_keyed(
    root: &Object<'_>,
    name: &str,
    id: &str,
    prune: &mut ObjectEdit,
) -> Result<(), StoreError> {
    let Some(value) = present(root.get(name)) else {
        return Ok(());
    };
    if name == "hidden_inline_thread_details" {
        let ids: Vec<String> = serde_json::from_str(value.get())?;
        if ids.iter().any(|hidden| hidden == id) {
            let kept: Vec<&String> = ids.iter().filter(|hidden| *hidden != id).collect();
            prune.set_value(name, &kept)?;
        }
        return Ok(());
    }
    let map = Object::of(value)?;
    let doomed: Vec<&str> = map
        .fields()
        .filter(|(key, origin)| match name {
            "thread_origins" => {
                *key == id
                    || serde_json::from_str::<HashMap<String, String>>(origin.get())
                        .is_ok_and(|origin| origin.values().any(|parent| parent == id))
            }
            "desktop_task_cursors" => key.rsplit_once('/').is_some_and(|(_, thread)| thread == id),
            _ => *key == id,
        })
        .map(|(key, _)| key)
        .collect();
    if !doomed.is_empty() {
        let edit = prune.merge(name);
        for key in doomed {
            edit.remove(key);
        }
    }
    Ok(())
}

fn clear_active(root: &Object<'_>, id: &str, edit: &mut ObjectEdit) -> Result<(), StoreError> {
    if let Some(active) = present(root.get(ACTIVE_THREAD_ID)) {
        if serde_json::from_str::<String>(active.get())? == id {
            edit.set(ACTIVE_THREAD_ID, RawValue::from_string("null".into())?);
        }
    }
    Ok(())
}

/// Move active thread `id` to the front of `archived_threads` as
/// `{ thread, archived_at, draft }`, as GPUI's archive does: `archived_at` is
/// left out when `None`, `draft` when empty. `edit` is applied to the thread
/// first (for example removing `peel.draft`). Its `title_requests`,
/// `quota_recoveries` and `interrupted_runs` entries go, and
/// `active_thread_id` becomes `null` if it was selected.
///
/// A thread that is not active is [`StoreError::MissingThread`].
pub fn archive_thread(
    doc: &str,
    id: &str,
    archived_at: Option<EpochMs>,
    draft: &str,
    edit: &ObjectEdit,
) -> Result<String, StoreError> {
    let edited;
    let doc = if edit.is_empty() {
        doc
    } else {
        edited = upsert_threads(doc, &[upsert(id, edit)])?;
        edited.as_str()
    };
    let shelves = Shelves::read(doc)?;
    let Some((index, record)) = shelves
        .find(id)?
        .filter(|(_, record)| record.shelf == Shelf::Active)
    else {
        return Err(StoreError::MissingThread(id.to_owned()));
    };
    let mut entry = ObjectEdit::new();
    entry.set(ARCHIVED_THREAD, record.thread.to_owned());
    if let Some(at) = archived_at {
        entry.set_value(keys::ARCHIVED_AT, &at)?;
    }
    if !draft.is_empty() {
        entry.set_value(keys::ARCHIVED_DRAFT, &draft)?;
    }
    let entry = build_object(&entry)?;
    let mut patch = Patch::new(doc);
    let active = shelves
        .active
        .ok_or_else(|| StoreError::Shape(THREADS.into()))?;
    patch.splice(active, &[index], &[], &[])?;
    let mut root = ObjectEdit::new();
    match shelves.archived {
        Some(archived) => patch.splice(archived, &[], &[&entry], &[])?,
        None => {
            root.set(
                ARCHIVED_THREADS,
                RawValue::from_string(format!("[{entry}]"))?,
            );
        }
    }
    for name in ["title_requests", "quota_recoveries", "interrupted_runs"] {
        prune_keyed(&shelves.root, name, id, &mut root)?;
    }
    clear_active(&shelves.root, id, &mut root)?;
    patch.object(&shelves.root, &root)?;
    patch.finish()
}

/// Move archived thread `id` to the front of `threads`, as GPUI's restore
/// does, and return the new text with the record's `draft` (empty when it
/// had none). The record's other keys are dropped with it. `edit` is applied
/// to the restored thread afterwards (for example setting `peel.draft`).
///
/// A thread that is not archived is [`StoreError::MissingThread`].
pub fn restore_thread(
    doc: &str,
    id: &str,
    edit: &ObjectEdit,
) -> Result<(String, String), StoreError> {
    let shelves = Shelves::read(doc)?;
    let Some((index, record)) = shelves
        .find(id)?
        .filter(|(_, record)| record.shelf == Shelf::Archived)
    else {
        return Err(StoreError::MissingThread(id.to_owned()));
    };
    let draft = match record
        .record
        .and_then(|record| Object::of(record).ok())
        .and_then(|record| present(record.get(keys::ARCHIVED_DRAFT)))
    {
        Some(draft) => serde_json::from_str::<String>(draft.get())?,
        None => String::new(),
    };
    let mut patch = Patch::new(doc);
    let archived = shelves
        .archived
        .ok_or_else(|| StoreError::Shape(ARCHIVED_THREADS.into()))?;
    patch.splice(archived, &[index], &[], &[])?;
    add_active(&mut patch, &shelves, &[record.thread.get()], &[])?;
    let restored = patch.finish()?;
    if edit.is_empty() {
        return Ok((restored, draft));
    }
    Ok((upsert_threads(&restored, &[upsert(id, edit)])?, draft))
}

fn upsert(id: &str, edit: &ObjectEdit) -> ThreadUpsert {
    ThreadUpsert {
        id: id.to_owned(),
        edit: edit.clone(),
        insert: Insert::Never,
    }
}

/// Apply `edit` to the top-level object. Use the thread functions for
/// `threads` and `archived_threads`.
pub fn edit_root(doc: &str, edit: &ObjectEdit) -> Result<String, StoreError> {
    let root = Object::parse(doc)?;
    let mut patch = Patch::new(doc);
    patch.object(&root, edit)?;
    patch.finish()
}

/// Apply `edit` to the top-level `peel` blob, creating it when the edit adds
/// something.
pub fn edit_peel(doc: &str, edit: &ObjectEdit) -> Result<String, StoreError> {
    let mut root = ObjectEdit::new();
    *root.merge(PEEL) = edit.clone();
    edit_root(doc, &root)
}

fn peel_value<'a>(doc: &'a str, name: &str) -> Result<Option<&'a RawValue>, StoreError> {
    let root = Object::parse(doc)?;
    let Some(peel) = present(root.get(PEEL)) else {
        return Ok(None);
    };
    Ok(present(Object::of(peel)?.get(name)))
}

/// `peel.store_version`, if Peel has adopted the file.
pub fn store_version(doc: &str) -> Result<Option<u32>, StoreError> {
    peel_value(doc, keys::root::STORE_VERSION)?
        .map(|value| serde_json::from_str(value.get()))
        .transpose()
        .map_err(Into::into)
}

/// The checkpoints listed under `peel.migrated`.
pub fn migrated(doc: &str) -> Result<Vec<MigratedCheckpoint>, StoreError> {
    Ok(peel_value(doc, keys::root::MIGRATED)?
        .map(|value| serde_json::from_str(value.get()))
        .transpose()?
        .unwrap_or_default())
}

/// Add `checkpoint` to `peel.migrated` unless it is listed already, in which
/// case the text comes back unchanged.
pub fn mark_migrated(doc: &str, checkpoint: &MigratedCheckpoint) -> Result<String, StoreError> {
    let mut list = migrated(doc)?;
    if list.contains(checkpoint) {
        return Ok(doc.to_owned());
    }
    list.push(checkpoint.clone());
    let mut edit = ObjectEdit::new();
    edit.set_value(keys::root::MIGRATED, &list)?;
    edit_peel(doc, &edit)
}
