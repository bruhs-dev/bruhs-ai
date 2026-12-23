use super::*;
use bruhs_models::{KnowledgeLink, KnowledgeLinkKind as Kind};

#[cfg(test)]
mod tests;

fn field<T: DeserializeOwned>(record: &Fields<'_>, key: &str) -> Result<T, SaveError> {
    let value = record.get(key).ok_or(SaveError::Conflict)?;
    serde_json::from_str(value.get()).map_err(|_| SaveError::Conflict)
}

fn target(record: &Fields<'_>, kind: Kind) -> Result<KnowledgeLink, SaveError> {
    let label = match kind {
        Kind::Project => "name",
        Kind::Person => "display_name",
        Kind::Document | Kind::Task | Kind::Meeting => "title",
    };
    Ok(KnowledgeLink {
        kind,
        target_id: field(record, "id")?,
        label: field(record, label)?,
    })
}

fn append(
    links: &mut Vec<KnowledgeLink>,
    rows: Option<&RawValue>,
    kind: Kind,
) -> Result<(), SaveError> {
    for row in array(rows)? {
        links.push(target(&object(row.get())?, kind)?);
    }
    Ok(())
}

pub(super) fn check_project(workspace: &Fields<'_>, link: &KnowledgeLink) -> Result<(), SaveError> {
    let mut projects = Vec::new();
    append(
        &mut projects,
        workspace.get("projects").copied(),
        Kind::Project,
    )?;
    let mut matches = projects
        .iter()
        .filter(|project| project.target_id == link.target_id);
    if link.target_id.trim().is_empty() || matches.next() != Some(link) || matches.next().is_some()
    {
        return Err(SaveError::Conflict);
    }
    Ok(())
}

fn meetings(cache: &RawValue, links: &mut Vec<KnowledgeLink>) -> Result<(), SaveError> {
    let cache = object(cache.get())?;
    let records = cache.get("records").ok_or(SaveError::Conflict)?;
    let records = object(records.get())?;
    let mut sorted = Vec::with_capacity(records.len());
    for (key, value) in records {
        let record = object(value.get())?;
        let meeting = target(&record, Kind::Meeting)?;
        let start: f64 = field(&record, "started_at_ms")?;
        let end = record
            .get("ended_at_ms")
            .map(|raw| serde_json::from_str::<Option<f64>>(raw.get()))
            .transpose()
            .map_err(|_| SaveError::Conflict)?
            .flatten();
        if key != meeting.target_id
            || key.len() > 128
            || !start.is_finite()
            || end.is_some_and(|time| !time.is_finite() || time < start)
        {
            return Err(SaveError::Conflict);
        }
        sorted.push((start, meeting));
    }
    sorted.sort_by(|a, b| b.0.total_cmp(&a.0));
    links.extend(sorted.into_iter().map(|(_, meeting)| meeting));
    Ok(())
}

pub(super) fn candidates(
    workspace: &Fields<'_>,
    current: &str,
) -> Result<Vec<KnowledgeLink>, SaveError> {
    let mut links = Vec::new();
    for (key, kind) in [
        ("knowledge_documents", Kind::Document),
        ("work_items", Kind::Task),
        ("projects", Kind::Project),
    ] {
        append(&mut links, workspace.get(key).copied(), kind)?;
    }
    if let Some(cache) = workspace.get("meeting_cache") {
        meetings(cache, &mut links)?;
    }
    if let Some(cache) = workspace.get("people_cache") {
        let people = object(cache.get())?;
        let first = links.len();
        append(&mut links, people.get("records").copied(), Kind::Person)?;
        if let Some(archives) = people.get("merge_archives") {
            let retired = object(archives.get())?;
            if links[first..]
                .iter()
                .any(|person| retired.contains_key(&person.target_id))
            {
                return Err(SaveError::Conflict);
            }
        }
    }
    let mut seen = HashSet::with_capacity(links.len());
    for link in &links {
        if link.target_id.trim().is_empty() || !seen.insert((link.kind, link.target_id.as_str())) {
            return Err(SaveError::Conflict);
        }
    }
    links.retain(|link| link.kind != Kind::Document || link.target_id != current);
    Ok(links)
}
