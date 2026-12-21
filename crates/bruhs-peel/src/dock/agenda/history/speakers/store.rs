use super::*;
use crate::dock::{
    library::load::{records, Object},
    workspace_edit::{commit, encode, object, Fields},
};
use bruhs_os::state_file::{reject_non_file, SaveError};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::value::RawValue;

const STALE: &str = "Recording or contact changed. Reopen this transcript before editing.";
const PARTIAL: &str = "The owner accepted this change. Retry to save it locally.";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Contacts {
    records: Vec<Object<Arc<PersonProfile>>>,
    pending_creates: HashSet<String>,
    merge_archives: HashMap<String, Box<RawValue>>,
}

fn decode<T: DeserializeOwned>(s: &str) -> Result<T, SaveError> {
    serde_json::from_str(s).map_err(|_| SaveError::Conflict)
}

fn people(fields: &Fields<'_>) -> Result<Vec<Arc<PersonProfile>>, SaveError> {
    let Some(raw) = fields.get("people_cache") else {
        return Ok(Vec::new());
    };
    let Object(cache): Object<Contacts> = decode(raw.get())?;
    let mut profiles =
        records(cache.records, |person| &person.id).map_err(|_| SaveError::Conflict)?;
    profiles.retain(|person| {
        valid_id(&person.id)
            && valid_label(&person.display_name)
            && !cache.pending_creates.contains(&person.id)
            && !cache.merge_archives.contains_key(&person.id)
    });
    profiles.sort_by_cached_key(|p| p.display_name.to_lowercase());
    Ok(profiles)
}

fn bytes(path: &Path) -> Result<Vec<u8>, SaveError> {
    reject_non_file(path).map_err(|_| SaveError::Conflict)?;
    std::fs::read(path).map_err(|_| SaveError::Conflict)
}

fn fields(data: &[u8]) -> Result<Fields<'_>, SaveError> {
    object(std::str::from_utf8(data).map_err(|_| SaveError::Conflict)?)
}

pub(super) fn contacts(path: &Path) -> Result<Arc<[Arc<PersonProfile>]>, ()> {
    bytes(path)
        .and_then(|data| people(&fields(&data)?))
        .map(Into::into)
        .map_err(|_| ())
}

fn patch(data: &[u8], review: &SpeakerReview, version: i64) -> Result<Vec<u8>, SaveError> {
    let mut root = fields(data)?;
    if let SpeakerChange::Link(person) = &review.change {
        if !people(&root)?.contains(person) {
            return Err(SaveError::Conflict);
        }
    }
    let mut cache = object(root.get("meeting_cache").ok_or(SaveError::Conflict)?.get())?;
    let id = &review.before.id;
    let transcripts = object(cache.get("transcripts").ok_or(SaveError::Conflict)?.get())?;
    let mut segments: Vec<bruhs_models::TranscriptSegment> =
        decode(transcripts.get(id).ok_or(SaveError::Conflict)?.get())?;
    bruhs_models::validate_transcript_records(id, &segments).map_err(|_| SaveError::Conflict)?;
    segments.retain(|s| !s.partial);
    segments.sort_by_key(|s| s.start_ms);
    if segments.as_slice() != review.segments.as_ref() {
        return Err(SaveError::Conflict);
    }
    let mut records = object(cache.get("records").ok_or(SaveError::Conflict)?.get())?;
    let raw = records.get(id).ok_or(SaveError::Conflict)?.get();
    let mut current: Meeting = decode(raw)?;
    current.audio_path = None;
    if current != *review.before {
        return Err(SaveError::Conflict);
    }
    let mut item = object(raw)?;
    let mut speakers: Vec<Box<RawValue>> = item
        .get("speakers")
        .map(|raw| decode(raw.get()))
        .transpose()?
        .unwrap_or_default();
    let corrected = review.corrected();
    if let Some(index) = current
        .speakers
        .iter()
        .position(|s| s.id == review.speaker_id)
    {
        let mut speaker = object(speakers[index].get())?;
        let label = encode(&corrected.label)?;
        let person = encode(&corrected.person_id)?;
        speaker.insert("label".into(), &label);
        if matches!(review.change, SpeakerChange::Link(_)) {
            speaker.insert("person_id".into(), &person);
        }
        speakers[index] = encode(&speaker)?;
    } else {
        speakers.push(encode(&corrected)?);
    }
    let list = encode(&speakers)?;
    let version = encode(&version)?;
    item.insert("speakers".into(), &list);
    item.insert("updated_at".into(), &version);
    let item = encode(&item)?;
    records.insert(id.clone(), &item);
    let records = encode(&records)?;
    cache.insert("records".into(), &records);
    let cache = encode(&cache)?;
    root.insert("meeting_cache".into(), &cache);
    serde_json::to_vec(&root).map_err(|_| SaveError::Conflict)
}

pub(super) fn save(
    path: &Path,
    host: &dyn SpeakerHost,
    review: &SpeakerReview,
) -> Result<Arc<Meeting>, &'static str> {
    if !review.valid() {
        return Err(STALE);
    }
    let data = bytes(path).map_err(|_| STALE)?;
    patch(&data, review, review.before.updated_at).map_err(|_| STALE)?;
    let after = host.change(review)?;
    if !review.accepts(&after) {
        return Err("The owner returned a different recording. Reload before retrying.");
    }
    commit(
        path,
        |data| patch(data, review, after.updated_at),
        &mut false,
        || {},
    )
    .map_err(|_| PARTIAL)?;
    Ok(Arc::new(after))
}
