use super::*;
use bruhs_models::{profile_fields, EditorDraft, RelationshipItem, RelationshipProfile};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id == id.trim() && !id.chars().any(char::is_control)
}

fn live_person(fields: &Fields<'_>, target: &str) -> Result<(), SaveError> {
    let cache = object(fields.get("people_cache").ok_or(SaveError::Conflict)?.get())?;
    let retired = cache
        .get("merge_archives")
        .map(|raw| object(raw.get()))
        .transpose()?
        .unwrap_or_default();
    let mut ids = HashSet::new();
    for raw in array(cache.get("records").copied())? {
        let person = object(raw.get())?;
        let id: String = serde_json::from_str(person.get("id").ok_or(SaveError::Conflict)?.get())
            .map_err(|_| SaveError::Conflict)?;
        if !valid_id(&id) || retired.contains_key(&id) || !ids.insert(id) {
            return Err(SaveError::Conflict);
        }
    }
    if !ids.contains(target) {
        return Err(SaveError::Conflict);
    }
    Ok(())
}

fn validate_items(items: &[RelationshipItem]) -> Result<(), SaveError> {
    let mut ids = HashSet::with_capacity(items.len());
    for item in items {
        if !valid_id(&item.id) || !ids.insert(&item.id) {
            return Err(SaveError::Conflict);
        }
    }
    Ok(())
}

fn activity(
    rows: &[&RawValue],
    current: &[RelationshipItem],
    next: &[RelationshipItem],
) -> Result<Box<RawValue>, SaveError> {
    let by_id: HashMap<_, _> = current
        .iter()
        .zip(rows.iter().copied())
        .map(|(item, raw)| (item.id.as_str(), (item, raw)))
        .collect();
    let mut result = Vec::with_capacity(next.len());
    for item in next {
        let Some(&(previous, raw)) = by_id.get(item.id.as_str()) else {
            if item.text.trim().is_empty() {
                return Err(SaveError::Conflict);
            }
            result.push(encode(item)?);
            continue;
        };
        if item == previous {
            result.push(raw.to_owned());
            continue;
        }
        if item.created_at_ms != previous.created_at_ms
            || item.source_record_id != previous.source_record_id
            || item.text.trim().is_empty()
        {
            return Err(SaveError::Conflict);
        }
        let mut fields = object(raw.get())?;
        let edited = encode(item)?;
        fields.extend(object(edited.get())?);
        result.push(encode(&fields)?);
    }
    encode(&result)
}

fn merge(
    raw: &RawValue,
    current: &RelationshipProfile,
    before: &RelationshipProfile,
    next: &RelationshipProfile,
) -> Result<Box<RawValue>, SaveError> {
    let mut fields = object(raw.get())?;
    let items = array(fields.get("items").copied())?;
    if items.len() != current.items.len() || items.iter().any(|row| !row.get().starts_with('{')) {
        return Err(SaveError::Conflict);
    }
    let mut draft = EditorDraft::new(profile_fields(before));
    draft.fields = profile_fields(next);
    let updated = encode(&next.updated_at_ms.max(current.updated_at_ms))?;
    fields.insert("updated_at_ms".into(), &updated);
    if next.items != before.items {
        if current.items != before.items || draft.dirty() {
            return Err(SaveError::Conflict);
        }
        let items = activity(&items, &current.items, &next.items)?;
        fields.insert("items".into(), &items);
        return encode(&fields);
    }
    let original = profile_fields(current);
    let details = draft
        .details_to_save(original.clone())
        .ok_or(SaveError::Conflict)?;
    let mut edits = Vec::new();
    for ((key, value), saved) in ["company", "role", "email", "phone", "location", "notes"]
        .into_iter()
        .zip(details)
        .zip(original)
    {
        if value != saved {
            edits.push((key, encode(&value)?));
        }
    }
    for (key, value) in &edits {
        fields.insert((*key).into(), value);
    }
    encode(&fields)
}

pub(super) fn patch(
    fields: &Fields<'_>,
    before: Option<&RelationshipProfile>,
    next: &RelationshipProfile,
) -> Result<Vec<u8>, SaveError> {
    live_person(fields, &next.person_id)?;
    if before.is_some_and(|original| original.person_id != next.person_id) {
        return Err(SaveError::Conflict);
    }
    validate_items(&next.items)?;
    if let Some(original) = before {
        validate_items(&original.items)?;
    }
    let mut rows = array(fields.get("relationships").copied())?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut found = None;
    for (index, row) in rows.iter().enumerate() {
        if !row.get().starts_with('{') {
            return Err(SaveError::Conflict);
        }
        let record: RelationshipProfile =
            serde_json::from_str(row.get()).map_err(|_| SaveError::Conflict)?;
        if !valid_id(&record.person_id) || !seen.insert(record.person_id.clone()) {
            return Err(SaveError::Conflict);
        }
        validate_items(&record.items)?;
        if record.person_id == next.person_id {
            found = Some((index, record));
        }
    }
    let empty = RelationshipProfile::new(&next.person_id, next.updated_at_ms);
    let changed;
    match found {
        Some((index, current)) => {
            changed = merge(rows[index], &current, before.unwrap_or(&empty), next)?;
            rows[index] = &changed;
        }
        None if before.is_none() => {
            changed = merge(encode(&empty)?.as_ref(), &empty, &empty, next)?;
            rows.push(&changed);
        }
        None => return Err(SaveError::Conflict),
    }
    let rows = encode(&rows)?;
    let mut fields = fields.clone();
    fields.insert("relationships".into(), &rows);
    serde_json::to_vec(&fields).map_err(|_| SaveError::from("Could not encode the workspace."))
}
