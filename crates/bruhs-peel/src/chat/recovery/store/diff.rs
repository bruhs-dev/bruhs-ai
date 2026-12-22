use super::view::{self, Thread, View};
use bruhs_models::logic::desktop_store::{
    self as store, keys, ListEdit, Object, ObjectEdit, Patch, Shelf, StoreError, ThreadRecord,
    ThreadUpsert,
};
use serde_json::{value::RawValue, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

mod artwork;
mod meeting_notes;
mod scripts;
mod shortcuts;

pub(super) fn apply(doc: &str, base: &View, next: &View) -> Result<String, StoreError> {
    let before: HashMap<&str, &Thread> = base.threads.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut doc = upserts(doc, &before, next)?;
    let shelves: HashMap<String, Shelf> = store::threads(&doc)?
        .into_iter()
        .map(|record| (record.id, record.shelf))
        .collect();
    for thread in &next.threads {
        if let Some(&shelf) = shelves.get(&thread.id) {
            doc = move_shelf(&doc, thread, shelf)?;
        }
    }
    let kept: HashSet<&str> = next.threads.iter().map(|t| t.id.as_str()).collect();
    for thread in &base.threads {
        if !kept.contains(thread.id.as_str()) {
            doc = store::remove_thread(&doc, &thread.id)?;
        }
    }
    let mut edit = ObjectEdit::new();
    let root = Object::parse(&doc)?;
    scripts::write(&root, base, next, &mut edit)?;
    merge(Some(&base.root), &next.root, Some(&root), &mut edit)?;
    if !Arc::ptr_eq(&base.checkouts, &next.checkouts) {
        let before = &base.checkouts;
        let after = &next.checkouts;
        if before.titles != after.titles {
            checkout_changes(
                &before.titles,
                &after.titles,
                edit.merge("project_list").merge("titles"),
            )?;
        }
        if before.grouping.overrides != after.grouping.overrides {
            checkout_changes(
                &before.grouping.overrides,
                &after.grouping.overrides,
                edit.merge("project_list")
                    .merge("grouping")
                    .merge("overrides"),
            )?;
        }
    }
    if !Arc::ptr_eq(&base.pulls, &next.pulls) {
        for (id, pull) in next.pulls.iter() {
            if kept.contains(id.as_str()) && base.pulls.get(id) != Some(pull) {
                edit.merge("known_thread_pulls").set_value(id, pull)?;
            }
        }
        for id in base.pulls.keys() {
            if !next.pulls.contains_key(id) && present(root.get("known_thread_pulls")).is_some() {
                edit.merge("known_thread_pulls").remove(id);
            }
        }
    }
    for (id, pending) in &next.titles {
        if base.titles.get(id) != Some(pending) {
            edit.merge("title_requests").set_value(id, pending)?;
        }
    }
    for id in base.titles.keys() {
        if !next.titles.contains_key(id) && present(root.get("title_requests")).is_some() {
            edit.merge("title_requests").remove(id);
        }
    }
    if let Some(rules) = next
        .shortcuts
        .as_deref()
        .filter(|_| base.shortcuts != next.shortcuts)
    {
        shortcuts::write(&root, rules, &mut edit)?;
    }
    let dropped: Vec<&String> = base.origins.difference(&next.origins).collect();
    if !dropped.is_empty() && present(root.get("thread_origins")).is_some() {
        let origins = edit.merge("thread_origins");
        for id in dropped {
            origins.remove(id);
        }
    }
    if !edit.is_empty() {
        doc = store::edit_root(&doc, &edit)?;
    }
    artwork::write(doc, &base.artwork, &next.artwork)
}

fn checkout_changes<T: PartialEq + serde::Serialize>(
    base: &HashMap<String, T>,
    next: &HashMap<String, T>,
    edit: &mut ObjectEdit,
) -> Result<(), StoreError> {
    for (key, value) in next {
        if base.get(key) != Some(value) {
            edit.set_value(key, value)?;
        }
    }
    for key in base.keys().filter(|k| !next.contains_key(*k)) {
        edit.remove(key);
    }
    Ok(())
}

fn upserts(doc: &str, before: &HashMap<&str, &Thread>, next: &View) -> Result<String, StoreError> {
    let records = store::threads(doc)?;
    let saved: HashMap<&str, &ThreadRecord<'_>> =
        records.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut upserts = Vec::new();
    for thread in &next.threads {
        let old = before.get(thread.id.as_str()).copied();
        let (edit, insert) = match (saved.get(thread.id.as_str()), old) {
            (Some(record), old) => (changes(old, thread, record.thread)?, store::Insert::Never),
            (None, None) => (created(thread)?, store::Insert::Back),
            (None, Some(_)) => continue,
        };
        if !edit.is_empty() {
            upserts.push(ThreadUpsert {
                id: thread.id.clone(),
                edit,
                insert,
            });
        }
    }
    if upserts.is_empty() {
        return Ok(doc.to_owned());
    }
    store::upsert_threads(doc, &upserts)
}

fn changes(
    old: Option<&Thread>,
    next: &Thread,
    saved: &RawValue,
) -> Result<ObjectEdit, StoreError> {
    let record = Object::of(saved)?;
    let mut edit = ObjectEdit::new();
    merge(
        old.map(|t| &t.fields),
        &next.fields,
        Some(&record),
        &mut edit,
    )?;
    let count = match present(record.get(keys::MESSAGES)) {
        Some(list) => serde_json::from_str::<Vec<&RawValue>>(list.get())?.len(),
        None => 0,
    };
    let empty = Vec::new();
    let before = old.map_or(&empty, |t| &t.messages);
    if let Some(list) = messages(before, &next.messages, count)? {
        edit.list(keys::MESSAGES, list);
    }
    Ok(edit)
}

pub(super) fn created(thread: &Thread) -> Result<ObjectEdit, StoreError> {
    let mut edit = ObjectEdit::new();
    for (name, value) in &thread.fields {
        if name == view::KIRO_CHOICES && value.as_object().is_some_and(Map::is_empty) {
            continue;
        }
        edit.set(name, store::raw(value)?);
    }
    let list = messages(&[], &thread.messages, 0)?.unwrap_or_else(|| ListEdit::new(0));
    edit.list(keys::MESSAGES, list);
    Ok(edit)
}

fn messages(
    before: &[Arc<crate::snapshot::StoredMessage>],
    next: &[Arc<crate::snapshot::StoredMessage>],
    saved: usize,
) -> Result<Option<ListEdit>, StoreError> {
    let mut list = ListEdit::new(next.len());
    let mut changed = next.len() != saved;
    for (index, message) in next.iter().enumerate() {
        let old = before.get(index);
        if index < saved && old.is_some_and(|old| Arc::ptr_eq(old, message)) {
            continue;
        }
        let fields = view::message(message)?;
        let old = old.map(|old| view::message(old)).transpose()?;
        if index < saved && old.as_ref() == Some(&fields) {
            continue;
        }
        changed = true;
        let same = index < saved && old.as_ref().is_some_and(|old| same_message(old, &fields));
        let item = if same {
            list.item(index)
        } else {
            list.replace(index)
        };
        for (name, value) in &fields {
            item.set(name, store::raw(value)?);
        }
    }
    Ok(changed.then_some(list))
}

fn same_message(old: &Map<String, Value>, next: &Map<String, Value>) -> bool {
    let text = |fields: &Map<String, Value>| {
        fields
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    old.get("role") == next.get("role")
        && old.get("started_at_ms").is_some_and(|at| !at.is_null())
        && old.get("started_at_ms") == next.get("started_at_ms")
        && text(next).starts_with(&text(old))
}

fn move_shelf(doc: &str, thread: &Thread, shelf: Shelf) -> Result<String, StoreError> {
    match (&thread.archived, shelf) {
        (Some((at, draft)), Shelf::Active) => {
            let mut edit = ObjectEdit::new();
            edit.merge(keys::PEEL).remove(keys::thread::DRAFT);
            store::archive_thread(doc, &thread.id, *at, draft, &edit)
        }
        (None, Shelf::Archived) => {
            let mut edit = ObjectEdit::new();
            if let Some(draft) = thread
                .fields
                .get(keys::PEEL)
                .and_then(|peel| peel.get(keys::thread::DRAFT))
            {
                edit.merge(keys::PEEL)
                    .set(keys::thread::DRAFT, store::raw(draft)?);
            }
            Ok(store::restore_thread(doc, &thread.id, &edit)?.0)
        }
        _ => Ok(doc.to_owned()),
    }
}

fn present(value: Option<&RawValue>) -> Option<&RawValue> {
    value.filter(|value| value.get() != "null")
}

fn opens(value: &RawValue, bracket: char) -> bool {
    value.get().trim_start().starts_with(bracket)
}

fn merge(
    base: Option<&Map<String, Value>>,
    next: &Map<String, Value>,
    saved: Option<&Object<'_>>,
    edit: &mut ObjectEdit,
) -> Result<(), StoreError> {
    for (name, value) in next {
        let old = base.and_then(|base| base.get(name));
        if old == Some(value) {
            continue;
        }
        let current = present(saved.and_then(|saved| saved.get(name)));
        if name == "meeting_notes" {
            edit.set(name, meeting_notes::merge(old, value, current)?);
            continue;
        }
        if name == "meeting_folders" {
            let previous: Vec<bruhs_models::MeetingFolder> = old
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()?
                .unwrap_or_default();
            let folders: Vec<bruhs_models::MeetingFolder> = serde_json::from_value(value.clone())?;
            let saved: Vec<bruhs_models::MeetingFolder> = current
                .map(|raw| serde_json::from_str(raw.get()))
                .transpose()?
                .unwrap_or_default();
            if saved != previous && saved != folders {
                return Err(StoreError::Invalid(
                    "Meeting folders changed. Reopen the workspace before editing them.".into(),
                ));
            }
            let encoded = crate::workspace_copy::folders::encode(current, &folders)?;
            edit.set(name, serde_json::from_slice(&encoded)?);
            continue;
        }
        if name == "custom_themes" && value.get("themes").is_some() {
            let library = current
                .map(|raw| serde_json::from_str::<Value>(raw.get()))
                .transpose()?
                .unwrap_or_default();
            if !library.is_null() && !library.is_object() {
                return Err(StoreError::Shape(name.to_owned()));
            }
            let changes = value
                .as_object()
                .ok_or_else(|| StoreError::Shape(name.to_owned()))?;
            for (key, desired) in changes {
                let previous = old.and_then(|v| v.get(key));
                if previous == Some(desired) {
                    continue;
                }
                let existing = library.get(key);
                if existing != previous && existing != Some(desired) {
                    return Err(StoreError::Invalid(
                        "The theme library changed. Reopen the workspace before editing themes."
                            .into(),
                    ));
                }
                edit.merge(name).set_value(key, desired)?;
            }
            continue;
        }
        match (value, current) {
            (Value::Object(inner), Some(current))
                if opens(current, '{') && name != view::KIRO_CHOICES =>
            {
                let current = Object::of(current)?;
                merge(
                    old.and_then(Value::as_object),
                    inner,
                    Some(&current),
                    edit.merge(name),
                )?;
            }
            (Value::Array(items), Some(current)) if opens(current, '[') => {
                let old = old.and_then(Value::as_array);
                if name == "suppressed_events" {
                    let removed: HashSet<_> = old
                        .into_iter()
                        .flatten()
                        .filter(|entry| !items.contains(entry))
                        .filter_map(Value::as_str)
                        .collect();
                    let mut exclusions: Vec<String> = serde_json::from_str(current.get())?;
                    exclusions.retain(|event| !removed.contains(event.as_str()));
                    edit.set_value(name, &exclusions)?;
                    continue;
                }
                match records(old, items, current)? {
                    Some(merged) => edit.set(name, RawValue::from_string(merged)?),
                    None => edit.set(name, store::raw(value)?),
                };
            }
            _ => {
                edit.set(name, store::raw(value)?);
            }
        }
    }
    Ok(())
}

fn identity(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn records(
    base: Option<&Vec<Value>>,
    next: &[Value],
    saved: &RawValue,
) -> Result<Option<String>, StoreError> {
    let items: Vec<&RawValue> = serde_json::from_str(saved.get())?;
    let parsed: Vec<Value> = items
        .iter()
        .map(|item| serde_json::from_str(item.get()))
        .collect::<Result<_, _>>()?;
    let all = || next.iter().chain(base.into_iter().flatten()).chain(&parsed);
    let Some(key) = ["id", "path"]
        .into_iter()
        .find(|key| all().next().is_some() && all().all(|item| identity(item, key).is_some()))
    else {
        return Ok(None);
    };
    let before: HashMap<String, &Value> = base
        .into_iter()
        .flatten()
        .filter_map(|item| Some((identity(item, key)?, item)))
        .collect();
    let mut on_disk = HashMap::new();
    for (raw, value) in items.iter().zip(&parsed) {
        if let Some(id) = identity(value, key) {
            if on_disk.insert(id.clone(), *raw).is_some() {
                return Ok(None);
            }
        }
    }
    let mut out = Vec::with_capacity(next.len());
    let mut seen = HashSet::new();
    for item in next {
        let Some(id) = identity(item, key) else {
            return Ok(None);
        };
        if !seen.insert(id.clone()) {
            return Ok(None);
        }
        let Some(fields) = item.as_object() else {
            return Ok(None);
        };
        match on_disk.get(&id) {
            Some(raw) if opens(raw, '{') => {
                let mut edit = ObjectEdit::new();
                let object = Object::of(raw)?;
                merge(
                    before.get(&id).and_then(|old| old.as_object()),
                    fields,
                    Some(&object),
                    &mut edit,
                )?;
                if edit.is_empty() {
                    out.push(raw.get().to_owned());
                } else {
                    let mut patch = Patch::new(raw.get());
                    patch.object(&object, &edit)?;
                    out.push(patch.finish()?);
                }
            }
            _ => out.push(serde_json::to_string(item)?),
        }
    }
    for (raw, value) in items.iter().zip(&parsed) {
        if identity(value, key).is_some_and(|id| !seen.contains(&id) && !before.contains_key(&id)) {
            out.push(raw.get().to_owned());
        }
    }
    Ok(Some(format!("[{}]", out.join(","))))
}
