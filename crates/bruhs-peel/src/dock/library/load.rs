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
    relationships: Vec<Object<Arc<bruhs_models::RelationshipProfile>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cache {
    records: Vec<Object<Arc<PersonProfile>>>,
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
        Page::People => {
            let data: People = workspace(source)?;
            let people = records(data.people_cache.0.records, |person| &person.id)?;
            let profiles = records(data.relationships, |profile| &profile.person_id)?;
            let profiles = profiles
                .into_iter()
                .map(|profile| (profile.person_id.clone(), profile))
                .collect();
            Ok(Content::People(people, Arc::new(profiles)))
        }
        _ => Err(()),
    }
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

pub(in crate::dock) fn meetings(path: &Path) -> Result<Vec<bruhs_models::Meeting>, ()> {
    let history: History = workspace(path)?;
    Ok(history.meeting_cache.0.records)
}

pub(in crate::dock) fn follow_ups(
    path: &Path,
    now: f64,
) -> Result<Vec<bruhs_models::FollowUp>, ()> {
    let data: People = workspace(path)?;
    let people = records(data.people_cache.0.records, |person| &person.id)?;
    Ok(bruhs_models::recent_follow_ups(
        people.iter().map(Arc::as_ref),
        now,
    ))
}

#[cfg(test)]
mod tests;
