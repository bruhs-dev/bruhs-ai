use super::*;
use bruhs_models::{KnowledgeCitation, KnowledgeLink, KnowledgeLinkKind};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

pub(super) fn apply(
    workspace: &Fields<'_>,
    record: &RawValue,
    before: &KnowledgeDocument,
    revision: &Revision,
    now: i64,
) -> Result<Box<RawValue>, SaveError> {
    let fields = object(record.get())?;
    let mut next = before.clone();
    let empty = encode(&Vec::<String>::new())?;
    match revision {
        Revision::Attach(added) => {
            let mut attachments = before.attachments.clone();
            let mut ids = attachments
                .iter()
                .map(|file| &file.id)
                .collect::<HashSet<_>>();
            if added
                .iter()
                .any(|file| file.id.is_empty() || !ids.insert(&file.id))
            {
                return Err(SaveError::Conflict);
            }
            attachments.extend_from_slice(added);
            if !next.update_attachments(attachments, now) {
                return Err(SaveError::Conflict);
            }
            let mut raw = array(fields.get("attachments").copied())?;
            let additions = added.iter().map(encode).collect::<Result<Vec<_>, _>>()?;
            raw.extend(additions.iter().map(AsRef::as_ref));
            let raw = encode(&raw)?;
            let updated = write_document(record, before, &next, None)?;
            let mut fields = object(updated.get())?;
            fields.insert("attachments".into(), &raw);
            encode(&fields)
        }
        Revision::Links(links) => {
            if !next.update_links(links.clone(), now) {
                return Err(SaveError::Conflict);
            }
            let raw = edited_links(workspace, &fields, before, links)?;
            let citations = fields.get("citations").copied().unwrap_or(&empty);
            write_document(record, before, &next, Some((&raw, citations)))
        }
        Revision::Restore(id) => {
            let mut matches = before
                .versions
                .iter()
                .enumerate()
                .filter(|(_, v)| v.id == *id);
            let (index, _) = matches.next().ok_or(SaveError::Conflict)?;
            if id.trim().is_empty() || matches.next().is_some() || !next.restore_version(id, now) {
                return Err(SaveError::Conflict);
            }
            let versions = array(fields.get("versions").copied())?;
            let version = object(versions.get(index).ok_or(SaveError::Conflict)?.get())?;
            let links = restore_links(workspace, &version, &next)?;
            let citations = version.get("citations").copied().unwrap_or(&empty);
            write_document(record, before, &next, Some((&links, citations)))
        }
        Revision::Citations(citations) => {
            if !next.update_citations(citations.clone(), now) {
                return Err(SaveError::Conflict);
            }
            let raw = edited_citations(workspace, &fields, before, citations)?;
            let links = fields.get("links").copied().unwrap_or(&empty);
            write_document(record, before, &next, Some((links, &raw)))
        }
    }
}

fn restore_links(
    workspace: &Fields<'_>,
    version: &Fields<'_>,
    document: &KnowledgeDocument,
) -> Result<Box<RawValue>, SaveError> {
    let mut links = array(version.get("links").copied())?;
    if links.len() != document.links.len() {
        return Err(SaveError::Conflict);
    }
    let Some(people) = workspace.get("people_cache") else {
        return encode(&links);
    };
    if !document
        .links
        .iter()
        .any(|l| l.kind == KnowledgeLinkKind::Person)
    {
        return encode(&links);
    }
    let cache = object(people.get())?;
    let Some(archived) = cache.get("merge_archives") else {
        return encode(&links);
    };
    let redirects = object(archived.get())?;
    let mut rewritten = Vec::new();
    for (index, link) in document.links.iter().enumerate() {
        if link.kind != KnowledgeLinkKind::Person {
            continue;
        }
        let mut target = link.target_id.clone();
        let mut seen = HashSet::new();
        while let Some(archive) = redirects.get(&target) {
            if !seen.insert(target) {
                return Err(SaveError::Conflict);
            }
            let fields = object(archive.get())?;
            let value = fields.get("target_id").ok_or(SaveError::Conflict)?;
            target = serde_json::from_str(value.get()).map_err(|_| SaveError::Conflict)?;
            if target.trim().is_empty() {
                return Err(SaveError::Conflict);
            }
        }
        if target != link.target_id {
            let mut fields = object(links[index].get())?;
            let target = encode(&target)?;
            fields.insert("target_id".into(), &target);
            rewritten.push((index, encode(&fields)?));
        }
    }
    for (index, value) in &rewritten {
        links[*index] = value;
    }
    encode(&links)
}

fn edited_links(
    workspace: &Fields<'_>,
    document: &Fields<'_>,
    before: &KnowledgeDocument,
    selected: &[KnowledgeLink],
) -> Result<Box<RawValue>, SaveError> {
    let previous = array(document.get("links").copied())?;
    if previous.len() != before.links.len() {
        return Err(SaveError::Conflict);
    }
    let mut retained = HashMap::with_capacity(previous.len());
    for (link, raw) in before.links.iter().zip(previous) {
        let key = (link.kind, link.target_id.as_str());
        if !raw.get().starts_with('{') || retained.insert(key, (link, raw)).is_some() {
            return Err(SaveError::Conflict);
        }
    }
    let mut additions = HashMap::new();
    let mut seen = HashSet::with_capacity(selected.len());
    let mut values = Vec::with_capacity(selected.len());
    for link in selected {
        let key = (link.kind, link.target_id.as_str());
        if link.target_id.trim().is_empty()
            || (link.kind == KnowledgeLinkKind::Document && link.target_id == before.id)
            || !seen.insert(key)
        {
            return Err(SaveError::Conflict);
        }
        if let Some((old, raw)) = retained.get(&key) {
            if *old != link {
                return Err(SaveError::Conflict);
            }
            values.push((*raw).to_owned());
        } else {
            additions.insert(
                (link.kind, link.target_id.clone()),
                (link.label.as_str(), false),
            );
            values.push(encode(link)?);
        }
    }
    if !additions.is_empty() {
        for candidate in targets::candidates(workspace, &before.id)? {
            let key = (candidate.kind, candidate.target_id);
            if let Some((label, found)) = additions.get_mut(&key) {
                if *found || *label != candidate.label.as_str() {
                    return Err(SaveError::Conflict);
                }
                *found = true;
            }
        }
        if additions.values().any(|(_, found)| !*found) {
            return Err(SaveError::Conflict);
        }
    }
    encode(&values)
}

fn edited_citations(
    workspace: &Fields<'_>,
    document: &Fields<'_>,
    before: &KnowledgeDocument,
    selected: &[KnowledgeCitation],
) -> Result<Box<RawValue>, SaveError> {
    let previous = array(document.get("citations").copied())?;
    let mut retained = HashMap::new();
    for (item, raw) in before.citations.iter().zip(previous) {
        if retained.insert(&item.clip_id, (item, raw)).is_some() {
            return Err(SaveError::Conflict);
        }
    }
    let mut available = HashSet::new();
    if selected
        .iter()
        .any(|item| !retained.contains_key(&item.clip_id))
    {
        #[derive(serde::Deserialize)]
        struct Source {
            id: String,
        }
        for source in array(workspace.get("source_clips").copied())? {
            let Source { id } =
                serde_json::from_str(source.get()).map_err(|_| SaveError::Conflict)?;
            if id.trim().is_empty() || !available.insert(id) {
                return Err(SaveError::Conflict);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut values = Vec::with_capacity(selected.len());
    for citation in selected {
        if !seen.insert(&citation.clip_id) {
            return Err(SaveError::Conflict);
        }
        if let Some((old, raw)) = retained.get(&citation.clip_id) {
            if *old != citation {
                return Err(SaveError::Conflict);
            }
            values.push((*raw).to_owned());
        } else {
            if !available.contains(&citation.clip_id) {
                return Err(SaveError::Conflict);
            }
            values.push(encode(citation)?);
        }
    }
    encode(&values)
}
