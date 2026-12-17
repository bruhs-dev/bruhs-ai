use super::*;

#[cfg(test)]
mod tests;

pub(super) fn patch(
    fields: &Fields<'_>,
    original: &Original,
    now: i64,
) -> Result<Vec<u8>, SaveError> {
    let records;
    let documents;
    let mut updated = fields.clone();
    match original {
        Original::Document(document) => {
            let mut owned = HashSet::with_capacity(document.attachments.len());
            for attachment in &document.attachments {
                let name = payload_key(&attachment.id);
                if name.is_empty()
                    || attachment.id.contains(['/', '\\', '\0'])
                    || !owned.insert(name)
                {
                    return Err(SaveError::Conflict);
                }
            }
            records = remove(
                fields.get("knowledge_documents").copied(),
                document.as_ref(),
                |doc| &doc.id,
                |other| {
                    owned.is_empty()
                        || other
                            .attachments
                            .iter()
                            .all(|a| !owned.contains(&payload_key(&a.id)))
                },
            )?;
            updated.insert("knowledge_documents".into(), &records);
        }
        Original::Source(source) => {
            records = remove(
                fields.get("source_clips").copied(),
                source.as_ref(),
                |clip| &clip.id,
                |_| true,
            )?;
            updated.insert("source_clips".into(), &records);
            documents =
                remove_citations(fields.get("knowledge_documents").copied(), &source.id, now)?;
            if let Some(revised) = documents.as_deref() {
                updated.insert("knowledge_documents".into(), revised);
            }
        }
    }
    serde_json::to_vec(&updated).map_err(|_| SaveError::from("Could not encode the workspace."))
}

fn payload_key(id: &str) -> String {
    id.trim_end_matches(['.', ' ']).to_lowercase()
}

fn record<T: DeserializeOwned>(
    raw: &RawValue,
    seen: &mut HashSet<String>,
    key: impl Fn(&T) -> &str,
) -> Result<T, SaveError> {
    if !raw.get().starts_with('{') {
        return Err(SaveError::Conflict);
    }
    let value: T = serde_json::from_str(raw.get()).map_err(|_| SaveError::Conflict)?;
    let id = key(&value);
    if id.trim().is_empty() || !seen.insert(id.to_owned()) {
        return Err(SaveError::Conflict);
    }
    Ok(value)
}

fn remove<T: DeserializeOwned + Eq>(
    collection: Option<&RawValue>,
    original: &T,
    key: impl Fn(&T) -> &str,
    compatible: impl Fn(&T) -> bool,
) -> Result<Box<RawValue>, SaveError> {
    let mut rows = array(collection)?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut found = None;
    for (index, raw) in rows.iter().enumerate() {
        let current = record(raw, &mut seen, &key)?;
        if key(&current) == key(original) {
            if &current != original {
                return Err(SaveError::Conflict);
            }
            object(raw.get())?;
            found = Some(index);
        } else if !compatible(&current) {
            return Err(SaveError::Conflict);
        }
    }
    rows.remove(found.ok_or(SaveError::Conflict)?);
    encode(&rows)
}

fn remove_citations(
    documents: Option<&RawValue>,
    clip_id: &str,
    now: i64,
) -> Result<Option<Box<RawValue>>, SaveError> {
    let mut rows = array(documents)?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut changes = Vec::new();
    let empty = encode(&Vec::<String>::new())?;
    for (index, raw) in rows.iter().enumerate() {
        let before = record::<KnowledgeDocument>(raw, &mut seen, |doc| &doc.id)?;
        if !before
            .citations
            .iter()
            .any(|citation| citation.clip_id == clip_id)
        {
            continue;
        }
        let fields = object(raw.get())?;
        let previous = array(fields.get("citations").copied())?;
        if previous.len() != before.citations.len() {
            return Err(SaveError::Conflict);
        }
        let mut citations = Vec::new();
        let mut retained = Vec::new();
        for (citation, value) in before.citations.iter().zip(previous) {
            if citation.clip_id.trim().is_empty() || !value.get().starts_with('{') {
                return Err(SaveError::Conflict);
            }
            if citation.clip_id != clip_id {
                citations.push(citation.clone());
                retained.push(value);
            }
        }
        let mut next = before.clone();
        next.update_citations(citations, now);
        let links = fields.get("links").copied().unwrap_or(&empty);
        let citations = encode(&retained)?;
        let revised = write_document(raw, &before, &next, Some((links, &citations)))?;
        changes.push((index, revised));
    }
    if changes.is_empty() {
        return Ok(None);
    }
    for (index, revised) in &changes {
        rows[*index] = revised;
    }
    encode(&rows).map(Some)
}
