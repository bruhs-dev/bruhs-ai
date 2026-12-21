use super::*;
use bruhs_os::state_file;
use serde::{
    de::{value::MapAccessDeserializer, DeserializeOwned, MapAccess, Visitor},
    Deserialize, Deserializer,
};
use std::{
    collections::HashSet,
    fmt,
    fs::File,
    io::{BufReader, ErrorKind},
    marker::PhantomData,
};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Knowledge {
    knowledge_documents: Vec<Object<KnowledgeDocument>>,
    source_clips: Vec<Object<SourceClip>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct People {
    people_cache: Object<Cache>,
    relationships: Vec<Object<bruhs_models::RelationshipProfile>>,
    #[serde(deserialize_with = "saved_conversations")]
    inbox_conversations: Vec<bruhs_models::InboxConversation>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cache {
    records: Vec<Object<Arc<PersonProfile>>>,
    pending_creates: HashSet<String>,
    #[serde(deserialize_with = "redirects")]
    merge_archives: std::collections::HashMap<String, Redirect>,
}

#[derive(Deserialize)]
struct Redirect {
    #[serde(default)]
    target_id: String,
}

#[derive(Default)]
pub(in crate::dock) struct Object<T>(pub(in crate::dock) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a workspace object")
            }

            fn visit_map<M: MapAccess<'de>>(self, fields: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(fields)).map(Object)
            }
        }

        deserializer.deserialize_map(Fields(PhantomData))
    }
}

fn redirects<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::HashMap<String, Redirect>, D::Error> {
    use serde::de::Error;
    let raw = Box::<serde_json::value::RawValue>::deserialize(deserializer)?;
    let archives = crate::dock::workspace_edit::object(raw.get())
        .map_err(|_| D::Error::custom("Ambiguous contact merge archive."))?;
    archives
        .into_iter()
        .map(|(id, record)| {
            let value = serde_json::from_str(record.get()).map_err(D::Error::custom)?;
            Ok((id, value))
        })
        .collect()
}

fn saved_conversations<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<bruhs_models::InboxConversation>, D::Error> {
    let raw = Box::<serde_json::value::RawValue>::deserialize(deserializer)?;
    Ok(serde_json::from_str(raw.get())
        .ok()
        .and_then(|values| records(values, |item: &bruhs_models::InboxConversation| &item.id).ok())
        .unwrap_or_default())
}

pub(in crate::dock) fn workspace<T: Default + DeserializeOwned>(source: &Path) -> Result<T, ()> {
    state_file::reject_non_file(source).map_err(|_| ())?;
    let file = match File::open(source) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(T::default()),
        Err(_) => return Err(()),
    };
    serde_json::from_reader::<_, Object<T>>(BufReader::new(file))
        .map(|object| object.0)
        .map_err(|_| ())
}

pub(in crate::dock) fn records<T>(
    rows: Vec<Object<T>>,
    key: impl Fn(&T) -> &str,
) -> Result<Vec<T>, ()> {
    let mut seen = HashSet::with_capacity(rows.len());
    for Object(row) in &rows {
        let id = key(row);
        if id.trim().is_empty() || !seen.insert(id) {
            return Err(());
        }
    }
    Ok(rows.into_iter().map(|row| row.0).collect())
}

pub(super) fn read(source: &Path, page: Page) -> Result<Content, ()> {
    match page {
        Page::Knowledge => {
            let data: Knowledge = workspace(source)?;
            let documents = records(data.knowledge_documents, |doc| &doc.id)?;
            let sources = records(data.source_clips, |source| &source.id)?;
            Ok(Content::Knowledge(Documents {
                document_index: Index::documents(&documents),
                source_index: Index::sources(&sources),
                documents,
                sources,
            }))
        }
        Page::People => directory(source, None),
        _ => Err(()),
    }
}

pub(in crate::dock) fn linked_person(
    source: &Path,
    row: &bruhs_models::InboxConversation,
    profile: &PersonProfile,
) -> Result<Content, ()> {
    directory(source, Some((row, profile)))
}

fn directory(
    source: &Path,
    link: Option<(&bruhs_models::InboxConversation, &PersonProfile)>,
) -> Result<Content, ()> {
    let data: People = workspace(source)?;
    let cache = data.people_cache.0;
    let people = records(cache.records, |person| &person.id)?;
    if let Some((row, profile)) = link {
        if row.linked_person_id() != Some(profile.id.as_str())
            || !data.inbox_conversations.contains(row)
            || !people.iter().any(|p| p.as_ref() == profile)
        {
            return Err(());
        }
    }
    let profiles = records(data.relationships, |profile| &profile.person_id)?;
    let mut suggestions = std::collections::HashMap::<String, Vec<String>>::new();
    for suggestion in bruhs_models::suggested_follow_ups(
        &profiles,
        &data.inbox_conversations,
        bruhs_models::EpochMs::now().as_millis(),
    ) {
        suggestions
            .entry(suggestion.person_id)
            .or_default()
            .push(suggestion.reason);
    }
    let profiles = profiles
        .into_iter()
        .map(Arc::new)
        .map(|profile| (profile.person_id.clone(), profile))
        .collect();
    let metadata = people::Metadata {
        suggestions,
        pending: cache.pending_creates,
        redirects: cache
            .merge_archives
            .into_iter()
            .map(|(id, link)| (id, link.target_id))
            .collect(),
    };
    if people
        .iter()
        .any(|person| metadata.redirects.contains_key(&person.id))
    {
        return Err(());
    }
    Ok(Content::People(
        people,
        Arc::new(profiles),
        Arc::new(metadata),
    ))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct History {
    meeting_cache: Object<MeetingCache>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MeetingCache {
    #[serde(deserialize_with = "meeting_records")]
    records: Vec<bruhs_models::Meeting>,
}

pub(in crate::dock) fn meeting_records<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<bruhs_models::Meeting>, D::Error> {
    struct Meetings;
    impl<'de> Visitor<'de> for Meetings {
        type Value = Vec<bruhs_models::Meeting>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("meetings keyed by ID")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut fields: M) -> Result<Self::Value, M::Error> {
            let mut seen = HashSet::new();
            let mut meetings = Vec::new();
            while let Some((id, Object(mut meeting))) =
                fields.next_entry::<String, Object<bruhs_models::Meeting>>()?
            {
                if id.trim().is_empty()
                    || id.len() > 128
                    || id != meeting.id
                    || !seen.insert(id)
                    || !meeting.started_at_ms.is_finite()
                    || meeting
                        .ended_at_ms
                        .is_some_and(|end| !end.is_finite() || end < meeting.started_at_ms)
                {
                    return Err(serde::de::Error::custom("Invalid saved meeting"));
                }
                meeting.audio_path = None;
                meetings.push(meeting);
            }
            Ok(meetings)
        }
    }
    deserializer.deserialize_map(Meetings)
}

pub(super) fn related(path: &Path, person: &PersonProfile) -> Result<Vec<related::Record>, ()> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Saved {
        people_cache: Object<Cache>,
        meeting_cache: Object<MeetingCache>,
        inbox_conversations: Vec<Object<bruhs_models::InboxConversation>>,
    }
    let data: Saved = workspace(path)?;
    let cache = data.people_cache.0;
    let people = records(cache.records, |person| &person.id)?;
    if !people.iter().any(|current| current.as_ref() == person)
        || cache.merge_archives.contains_key(&person.id)
    {
        return Err(());
    }
    let mut meetings = data.meeting_cache.0.records;
    let metadata = people::Metadata {
        redirects: cache
            .merge_archives
            .into_iter()
            .map(|(key, r)| (key, r.target_id))
            .collect(),
        ..Default::default()
    };
    if people
        .iter()
        .any(|p| metadata.redirects.contains_key(&p.id))
    {
        return Err(());
    }
    for meeting in &mut meetings {
        let speakers = meeting
            .speakers
            .iter_mut()
            .map(|speaker| &mut speaker.person_id);
        let owners = meeting
            .summary
            .iter_mut()
            .flat_map(|summary| &mut summary.action_items)
            .map(|item| &mut item.assignee_person_id);
        for id in speakers.chain(owners).flatten() {
            if metadata.resolve(id) == Some(person.id.as_str()) {
                id.clone_from(&person.id);
            }
        }
    }
    let conversations = records(data.inbox_conversations, |item| &item.id)?;
    Ok(related::collect(person, &meetings, &conversations))
}

pub(in crate::dock) fn meetings(path: &Path) -> Result<Vec<bruhs_models::Meeting>, ()> {
    let history: History = workspace(path)?;
    Ok(history.meeting_cache.0.records)
}

pub(in crate::dock) fn follow_ups(
    path: &Path,
    now: f64,
) -> Result<Vec<bruhs_models::FollowUp>, ()> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Directory {
        people_cache: Object<Cache>,
    }
    let data: Directory = workspace(path)?;
    let cache = data.people_cache.0;
    let people = records(cache.records, |person| &person.id)?;
    Ok(bruhs_models::recent_follow_ups(
        people.iter().map(Arc::as_ref),
        now,
    ))
}

#[cfg(test)]
mod tests;
