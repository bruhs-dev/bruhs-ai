use super::*;
use crate::dock::{
    library::load::{self, Object},
    workspace_edit::{self, encode, object, Fields},
};
use bruhs_models::{InboxMessage, InboxParticipant, Uuid};
use bruhs_os::state_file::SaveError;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{cell::RefCell, collections::HashSet, path::Path};

#[derive(Default, Deserialize)]
#[serde(default)]
struct People {
    records: Vec<Object<PersonProfile>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Disk {
    inbox_conversations: Vec<Object<Conversation>>,
    people_cache: Object<People>,
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub(super) conversations: Vec<Conversation>,
    pub(super) people: Vec<PersonProfile>,
    pub(super) directory: Option<InboxDirectory>,
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = HashSet::new();
    ids.into_iter()
        .all(|id| !id.trim().is_empty() && seen.insert(id))
}

impl Disk {
    fn validate(self) -> Result<Catalog, ()> {
        let conversations = load::records(self.inbox_conversations, |row| &row.id)?;
        for row in &conversations {
            if !unique(row.messages.iter().map(|m| m.id.as_str()))
                || !unique(row.participants.iter().map(|p| p.id.as_str()))
            {
                return Err(());
            }
        }
        let people = load::records(self.people_cache.0.records, |p| &p.id)?;
        Ok(Catalog {
            conversations,
            people,
            directory: None,
        })
    }
}

impl Catalog {
    fn index(mut self) -> Arc<Self> {
        self.directory = Some(InboxDirectory::new(&self.conversations));
        Arc::new(self)
    }
    pub(super) fn get(&self, id: &str) -> Option<&Conversation> {
        self.conversations.iter().find(|c| c.id == id)
    }
}

pub(super) fn load(path: &Path) -> Result<Arc<Catalog>, ()> {
    load::workspace::<Disk>(path)?
        .validate()
        .map(Catalog::index)
}

pub(super) enum Change {
    Import(Box<Conversation>),
    Replace {
        before: Box<Conversation>,
        next: Option<Box<Conversation>>,
    },
}

impl Import {
    pub(super) fn conversation(&self) -> Conversation {
        let now = now();
        let sender = self.sender.trim();
        let mut conversation = Conversation::new(
            self.source,
            &self.subject,
            vec![InboxParticipant {
                id: Uuid::new_v4().to_string(),
                display_name: sender.into(),
                address: if self.source == InboxSource::Email {
                    self.address.trim().into()
                } else {
                    String::new()
                },
                person_id: None,
            }],
            now,
        );
        conversation.receive(InboxMessage::incoming(sender, self.body.trim(), now));
        conversation.mark_read(true);
        conversation
    }
}

fn array<'a>(fields: &Fields<'a>, name: &str) -> Result<Vec<&'a RawValue>, SaveError> {
    fields
        .get(name)
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|_| SaveError::Conflict)
        .map(Option::unwrap_or_default)
}

fn revise<T: serde::Serialize + PartialEq>(
    fields: &Fields<'_>,
    name: &str,
    before: &[T],
    next: &[T],
    keys: &[&str],
) -> Result<Box<RawValue>, SaveError> {
    let raw = array(fields, name)?;
    if raw.len() != before.len() || next.len() < before.len() {
        return Err(SaveError::Conflict);
    }
    let mut result = Vec::with_capacity(next.len());
    for (i, item) in next.iter().enumerate() {
        if i >= before.len() {
            result.push(encode(item)?);
        } else if &before[i] == item {
            result.push(raw[i].to_owned());
        } else {
            let mut original = object(raw[i].get())?;
            let encoded = encode(item)?;
            let updated = object(encoded.get())?;
            for &key in keys {
                if let Some(value) = updated.get(key) {
                    original.insert(key.into(), value);
                } else {
                    original.remove(key);
                }
            }
            result.push(encode(&original)?);
        }
    }
    encode(&result)
}

fn update(
    raw: &RawValue,
    before: &Conversation,
    next: &Conversation,
) -> Result<Box<RawValue>, SaveError> {
    let mut fields = object(raw.get())?;
    let participants;
    if before.participants != next.participants {
        participants = revise(
            &fields,
            "participants",
            &before.participants,
            &next.participants,
            &["person_id"],
        )?;
        fields.insert("participants".into(), &participants);
    }
    let messages;
    if before.messages != next.messages {
        messages = revise(
            &fields,
            "messages",
            &before.messages,
            &next.messages,
            &["body", "error", "send_state", "sent_at_ms"],
        )?;
        fields.insert("messages".into(), &messages);
    }
    let previous = encode(before)?;
    let previous = object(previous.get())?;
    let new = encode(next)?;
    let new = object(new.get())?;
    for key in [
        "labels",
        "archived",
        "unread",
        "snoozed_until_ms",
        "updated_at_ms",
    ] {
        if previous.get(key).map(|v| v.get()) != new.get(key).map(|v| v.get()) {
            fields.insert(key.into(), new.get(key).ok_or(SaveError::Conflict)?);
        }
    }
    encode(&fields)
}

fn patch(bytes: &[u8], change: &Change) -> Result<(Vec<u8>, Catalog), SaveError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SaveError::Conflict)?;
    let mut fields = object(text)?;
    if fields
        .get("threads")
        .is_some_and(|v| !v.get().starts_with('['))
    {
        return Err(SaveError::Conflict);
    }
    let disk: Disk = serde_json::from_str(text).map_err(|_| SaveError::Conflict)?;
    let mut data = disk.validate().map_err(|_| SaveError::Conflict)?;
    let mut rows = array(&fields, "inbox_conversations")?;
    let changed;
    match change {
        Change::Import(row) => {
            if data.get(&row.id).is_some() {
                return Err(SaveError::Conflict);
            }
            let mut row = row.as_ref().clone();
            let person = bruhs_models::unique_person_named(
                data.people.iter(),
                &row.participants[0].display_name,
            );
            row.link_person(person.map(|p| p.id.clone()));
            changed = encode(&row)?;
            data.conversations.insert(0, row);
            rows.insert(0, &changed);
        }
        Change::Replace { before, next } => {
            let i = data
                .conversations
                .iter()
                .position(|c| c == before.as_ref())
                .ok_or(SaveError::Conflict)?;
            if let Some(after) = next {
                if before.id != after.id
                    || (before.linked_person_id() != after.linked_person_id()
                        && after
                            .linked_person_id()
                            .is_some_and(|id| !data.people.iter().any(|p| p.id == id)))
                {
                    return Err(SaveError::Conflict);
                }
                changed = update(rows[i], before, after)?;
                data.conversations[i] = after.as_ref().clone();
                rows[i] = &changed;
            } else {
                data.conversations.remove(i);
                rows.remove(i);
            }
        }
    }
    let rows = encode(&rows)?;
    fields.insert("inbox_conversations".into(), &rows);
    Ok((
        serde_json::to_vec(&fields).map_err(|_| SaveError::Conflict)?,
        data,
    ))
}

pub(super) struct Submission {
    path: PathBuf,
    change: Change,
    result: std::sync::OnceLock<Result<Arc<Catalog>, &'static str>>,
}

impl Submission {
    pub(super) fn new(path: PathBuf, change: Change) -> Self {
        Self {
            path,
            change,
            result: Default::default(),
        }
    }

    pub(super) fn finish(&self) -> Result<Arc<Catalog>, &'static str> {
        self.result.get_or_init(|| self.commit()).clone()
    }

    fn commit(&self) -> Result<Arc<Catalog>, &'static str> {
        let result = RefCell::new(None);
        workspace_edit::commit(
            &self.path,
            |bytes| {
                let (updated, data) = patch(bytes, &self.change)?;
                *result.borrow_mut() = Some(data);
                Ok(updated)
            },
            &mut false,
            || {},
        )
        .map_err(|error| match error {
            SaveError::Busy => "Workspace busy. Try saving again.",
            SaveError::Conflict => "Conversation changed. Copy your edits before reloading.",
            SaveError::Io(_) => "Couldn’t save locally. Check the workspace and retry.",
        })?;
        result
            .into_inner()
            .map(Catalog::index)
            .ok_or("Couldn’t confirm save.")
    }
}
