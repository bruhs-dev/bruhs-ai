use super::*;
use crate::dock::workspace_edit::{commit, encode, object, Fields};
use bruhs_models::{
    merge_relationship_context, retarget_person_links, CaptureKind, CaptureRecord,
    InboxConversation, PersonLinkSet, RelationshipProfile,
};
use serde::de::DeserializeOwned;
use serde_json::{json, value::RawValue, Value};
use std::collections::{HashMap, HashSet};

const STALE: &str = "Contacts or private links changed. Reload People before saving.";
const INCOMPLETE: &str = "Server updated. Retry this change to finish saving private links.";

fn decode<T: DeserializeOwned>(raw: &str) -> Result<T, SaveError> {
    serde_json::from_str(raw).map_err(|_| SaveError::Conflict)
}

fn rows<T: DeserializeOwned>(
    fields: &Fields<'_>,
    name: &str,
    key: impl Fn(&T) -> &str,
) -> Result<(Vec<T>, Vec<Value>), SaveError> {
    let Some(raw) = fields.get(name) else {
        return Ok(Default::default());
    };
    let checked = load::records(decode(raw.get())?, key).map_err(|_| SaveError::Conflict)?;
    let values = decode(raw.get())?;
    Ok((checked, values))
}

fn update(raw: &mut Value, record: &impl serde::Serialize) -> Result<(), SaveError> {
    let fields = serde_json::to_value(record).map_err(|_| SaveError::Conflict)?;
    raw.as_object_mut()
        .ok_or(SaveError::Conflict)?
        .extend(fields.as_object().ok_or(SaveError::Conflict)?.clone());
    Ok(())
}

impl Request {
    pub(in crate::dock::library::editor) fn commit(self, path: &Path) -> Result<(), &'static str> {
        bruhs_os::state_file::reject_non_file(path).map_err(|_| STALE)?;
        let bytes = std::fs::read(path).map_err(|_| STALE)?;
        let now = EpochMs::now().as_millis();
        let target = match &self.change {
            PersonChange::Merge(target) => target,
            _ => &self.source,
        };
        self.patch(&bytes, target, now).map_err(|_| STALE)?;
        let saved = self.host.change(&self.source, &self.change)?;
        if !self.change.accepts(&self.source, &saved) {
            return Err("The server returned a different profile. Verify before retrying.");
        }
        commit(
            path,
            |bytes| self.patch(bytes, &saved, now),
            &mut false,
            || {},
        )
        .map_err(|_| INCOMPLETE)
    }

    fn patch(&self, bytes: &[u8], saved: &PersonProfile, now: i64) -> Result<Vec<u8>, SaveError> {
        let mut fields = object(std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?)?;
        let mut cache = object(fields.get("people_cache").ok_or(SaveError::Conflict)?.get())?;
        let (people, mut records) = rows::<PersonProfile>(&cache, "records", |p| &p.id)?;
        let pending: HashSet<String> = cache
            .get("pending_creates")
            .map(|raw| decode(raw.get()))
            .transpose()?
            .unwrap_or_default();
        let mut archives = cache
            .get("merge_archives")
            .map(|raw| object(raw.get()))
            .transpose()?
            .unwrap_or_default();
        let position = |before: &PersonProfile| {
            if before.id.trim() != before.id
                || bruhs_models::ids::validate_id(&before.id).is_err()
                || before.display_name.trim().is_empty()
                || pending.contains(&before.id)
                || archives.contains_key(&before.id)
            {
                return Err(SaveError::Conflict);
            }
            people
                .iter()
                .position(|p| p == before)
                .ok_or(SaveError::Conflict)
        };
        let source = position(&self.source)?;
        let mut transfers = Vec::new();
        let archive;
        let archives_json;
        if let PersonChange::Merge(target) = &self.change {
            let to = position(target)?;
            if to == source {
                return Err(SaveError::Conflict);
            }
            let (profiles, mut original) =
                rows::<RelationshipProfile>(&fields, "relationships", |p| &p.person_id)?;
            let current = |id: &str| profiles.iter().find(|p| p.person_id == id);
            let raw = |id: &str| {
                profiles
                    .iter()
                    .position(|p| p.person_id == id)
                    .map(|i| &original[i])
            };
            let from = &self.source.id;
            for id in [from, &target.id] {
                if current(id) != self.profiles.get(id).map(AsRef::as_ref) {
                    return Err(SaveError::Conflict);
                }
            }
            let next = merge_relationship_context(
                from,
                &target.id,
                current(from),
                current(&target.id),
                now,
            )
            .map_err(|_| SaveError::Conflict)?;
            let links = move_links(&fields, from, &target.id, &mut transfers)?;
            archive = encode(&json!({
                "source": records[source],"target":records[to],"source_was_pending":false,
                "source_relationship":raw(from),"target_relationship":raw(&target.id),
                "target_id":target.id,"links":links
            }))?;
            archives.insert(from.clone(), &archive);
            archives_json = encode(&archives)?;
            cache.insert("merge_archives".into(), &archives_json);
            if let Some(next) = next.filter(|_| current(from).is_some()) {
                let mut merged = raw(&target.id)
                    .or_else(|| raw(from))
                    .ok_or(SaveError::Conflict)?
                    .clone();
                update(&mut merged, &next)?;
                let mut items = HashMap::new();
                for value in [raw(from), raw(&target.id)].into_iter().flatten() {
                    for item in value["items"].as_array().into_iter().flatten() {
                        let id = item["id"].as_str().ok_or(SaveError::Conflict)?;
                        if items
                            .insert(id, item)
                            .is_some_and(|previous| previous != item)
                        {
                            return Err(SaveError::Conflict);
                        }
                    }
                }
                merged["items"] = Value::Array(
                    next.items
                        .iter()
                        .map(|item| {
                            items
                                .get(item.id.as_str())
                                .map(|v| (*v).clone())
                                .ok_or(SaveError::Conflict)
                        })
                        .collect::<Result<_, _>>()?,
                );
                original.retain(|v| v["person_id"] != *from && v["person_id"] != target.id);
                original.push(merged);
                transfers.push(("relationships", encode(&original)?));
            }
            update(&mut records[to], saved)?;
            records.remove(source);
        } else {
            if let PersonChange::Aliases(aliases) = &self.change {
                for alias in aliases
                    .iter()
                    .filter(|name| !self.source.aliases.contains(name))
                {
                    bruhs_models::review_alias(&people, &self.source.id, alias)
                        .map_err(|_| SaveError::Conflict)?;
                }
            }
            update(&mut records[source], saved)?;
        }
        let records = encode(&records)?;
        cache.insert("records".into(), &records);
        let cache = encode(&cache)?;
        fields.insert("people_cache".into(), &cache);
        for (key, value) in &transfers {
            fields.insert((*key).into(), value);
        }
        serde_json::to_vec(&fields).map_err(|_| SaveError::Conflict)
    }
}

type Transfers = Vec<(&'static str, Box<RawValue>)>;

fn move_links(
    fields: &Fields<'_>,
    from: &str,
    to: &str,
    transfers: &mut Transfers,
) -> Result<PersonLinkSet, SaveError> {
    let (mut conversations, mut inbox) =
        rows::<InboxConversation>(fields, "inbox_conversations", |c| &c.id)?;
    let (mut documents, mut knowledge) =
        rows::<KnowledgeDocument>(fields, "knowledge_documents", |d| &d.id)?;
    let (captures, mut originals) = rows::<CaptureRecord>(fields, "captures", |c| &c.id)?;
    for conversation in &conversations {
        let mut seen = HashSet::new();
        if conversation.participants.iter().any(|participant| {
            participant.id.trim().is_empty() || !seen.insert(participant.id.as_str())
        }) {
            return Err(SaveError::Conflict);
        }
    }
    let links = retarget_person_links(from, to, &mut conversations, &mut documents);
    if !links.participants.is_empty() {
        for (conversation, raw) in conversations.iter().zip(&mut inbox) {
            for (i, participant) in conversation.participants.iter().enumerate() {
                if participant.person_id.as_deref() == Some(to)
                    && raw["participants"][i]["person_id"] == from
                {
                    raw["participants"][i]["person_id"] = json!(to);
                }
            }
        }
        transfers.push(("inbox_conversations", encode(&inbox)?));
    }
    if !links.document_links.is_empty() {
        for (doc, raw) in documents.iter().zip(&mut knowledge) {
            for (i, link) in doc.links.iter().enumerate() {
                if link.target_id == to && raw["links"][i]["target_id"] == from {
                    raw["links"][i]["target_id"] = json!(to);
                }
            }
        }
        transfers.push(("knowledge_documents", encode(&knowledge)?));
    }
    let mut moved = false;
    for (capture, raw) in captures.iter().zip(&mut originals) {
        if capture.kind == CaptureKind::Contact && capture.target_id.as_deref() == Some(from) {
            raw["target_id"] = json!(to);
            moved = true;
        }
    }
    if moved {
        transfers.push(("captures", encode(&originals)?));
    }
    Ok(links)
}
