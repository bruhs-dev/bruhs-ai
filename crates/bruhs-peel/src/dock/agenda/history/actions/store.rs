use super::*;
mod deletion;
use crate::dock::{
    library::load::{meeting_records, workspace, Object},
    workspace_edit::{commit, encode, object, Fields},
};
use bruhs_os::state_file::{reject_non_file, SaveError};
pub(super) use deletion::remove;
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Saved {
    meeting_cache: Object<Cache>,
    #[serde(deserialize_with = "decode_actions")]
    meeting_actions: SavedActions,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Cache {
    #[serde(deserialize_with = "meeting_records")]
    records: Vec<Meeting>,
}
pub(in crate::dock::agenda::history) struct SavedActions(Result<ActionCheckpoints, ()>);
impl Default for SavedActions {
    fn default() -> Self {
        Self(Ok(ActionCheckpoints::default()))
    }
}
fn decode_actions<'de, D: Deserializer<'de>>(de: D) -> Result<SavedActions, D::Error> {
    let raw = Box::<RawValue>::deserialize(de)?;
    Ok(SavedActions(checkpoints(raw.get()).map_err(|_| ())))
}
fn checkpoints(raw: &str) -> Result<ActionCheckpoints, SaveError> {
    object(raw)?;
    serde_json::from_str(raw).map_err(|_| SaveError::Conflict)
}
impl SavedActions {
    pub(in crate::dock::agenda::history) fn record(&self, meeting: Meeting) -> Arc<Record> {
        let mut entry = Record::from(meeting);
        entry.checkpoint = self
            .0
            .as_ref()
            .map(|a| a.0.get(&entry.id).cloned())
            .map_err(|_| ());
        Arc::new(entry)
    }
}
pub(in crate::dock::agenda::history) fn read(
    path: &Path,
) -> Result<(Vec<Meeting>, SavedActions), ()> {
    let data = workspace::<Saved>(path)?;
    Ok((data.meeting_cache.0.records, data.meeting_actions))
}
fn actions(root: &Fields<'_>) -> Result<ActionCheckpoints, SaveError> {
    root.get("meeting_actions")
        .map(|entry| checkpoints(entry.get()))
        .transpose()
        .map(Option::unwrap_or_default)
}
fn guard<'a>(data: &'a [u8], record: &Record) -> Result<Fields<'a>, SaveError> {
    let root = object(std::str::from_utf8(data).map_err(|_| SaveError::Conflict)?)?;
    let cache = object(root.get("meeting_cache").ok_or(SaveError::Conflict)?.get())?;
    let records = object(cache.get("records").ok_or(SaveError::Conflict)?.get())?;
    let raw = records.get(&record.id).ok_or(SaveError::Conflict)?.get();
    object(raw)?;
    let mut current: Meeting = serde_json::from_str(raw).map_err(|_| SaveError::Conflict)?;
    current.audio_path = None;
    if &current != record.source.as_ref()
        || actions(&root)?.0.get(&record.id)
            != record
                .checkpoint
                .as_ref()
                .map_err(|_| SaveError::Conflict)?
                .as_ref()
    {
        return Err(SaveError::Conflict);
    }
    Ok(root)
}
fn bytes(path: &Path) -> Result<Vec<u8>, &'static str> {
    reject_non_file(path).map_err(|_| STALE)?;
    std::fs::read(path).map_err(|_| STALE)
}
pub(super) fn matches(path: &Path, record: &Record) -> bool {
    bytes(path).is_ok_and(|data| guard(&data, record).is_ok())
}
fn patch(data: &[u8], before: &Record, after: &Record) -> Result<Vec<u8>, SaveError> {
    let mut root = guard(data, before)?;
    let mut pending = actions(&root)?;
    let id = &before.id;
    if let Some(c) = after.checkpoint.as_ref().map_err(|_| SaveError::Conflict)? {
        pending.0.insert(id.clone(), c.clone());
    } else {
        pending.0.remove(id);
    }
    let requests = encode(&pending)?;
    checkpoints(requests.get())?;
    if before.checkpoint != after.checkpoint {
        root.insert("meeting_actions".into(), &requests);
    }
    let cache_value;
    if before.source != after.source {
        let mut cache = object(root.get("meeting_cache").ok_or(SaveError::Conflict)?.get())?;
        let mut records = object(cache.get("records").ok_or(SaveError::Conflict)?.get())?;
        let mut item = object(records.get(id).ok_or(SaveError::Conflict)?.get())?;
        let mut fields = Vec::new();
        if before.summary != after.summary {
            fields.push(("summary", encode(&after.summary)?));
        }
        if before.thread_id != after.thread_id {
            fields.push(("thread_id", encode(&after.thread_id)?));
        }
        if before.skip_observations != after.skip_observations {
            fields.push(("skip_observations", encode(&after.skip_observations)?));
        }
        fields.push(("updated_at", encode(&after.updated_at)?));
        for (key, value) in &fields {
            item.insert((*key).into(), value);
        }
        let item = encode(&item)?;
        records.insert(id.clone(), &item);
        let records = encode(&records)?;
        cache.insert("records".into(), &records);
        cache_value = encode(&cache)?;
        root.insert("meeting_cache".into(), &cache_value);
    }
    let bytes = serde_json::to_vec(&root).map_err(|_| SaveError::Conflict)?;
    guard(&bytes, after)?;
    Ok(bytes)
}
fn save(path: &Path, before: &Record, after: &Record) -> Result<(), &'static str> {
    commit(path, |data| patch(data, before, after), &mut false, || {})
        .map_err(|_| "Couldn’t save this meeting. Reload Meetings before retrying.")
}

fn approved(record: &Record, meeting: Meeting) -> Result<Record, &'static str> {
    if meeting.updated_at < record.updated_at {
        return Err(STALE);
    }
    let mut expected = record.source.as_ref().clone();
    expected.updated_at = meeting.updated_at;
    expected.summary.clone_from(&meeting.summary);
    expected.thread_id.clone_from(&meeting.thread_id);
    expected.skip_observations = meeting.skip_observations;
    if expected != meeting {
        return Err(STALE);
    }
    Ok(Record::from(meeting))
}
fn request(
    record: &Record,
    intent: Intent,
    extract: bool,
    foreign: Option<&SummaryGenerationRequest>,
) -> Result<(Change, Checkpoint), &'static str> {
    if let Some(checkpoint) = record.checkpoint.as_ref().map_err(|_| INVALID)? {
        return match intent {
            Intent::Load => Ok((Change::LoadLatest, checkpoint.clone())),
            Intent::Cancel if checkpoint.generation.is_some() => {
                Ok((Change::CancelGeneration, checkpoint.clone()))
            }
            _ => Err(INVALID),
        };
    }
    let mut checkpoint = Checkpoint {
        token: Uuid::new_v4().to_string(),
        minimum_version: record.updated_at,
        expected: None,
        generation: None,
    };
    let action = match (intent, foreign) {
        (Intent::Cancel, Some(request)) if request.meeting_id == record.id && request.valid() => {
            checkpoint.token.clone_from(&request.request_id);
            checkpoint.generation = Some(request.clone());
            Change::CancelGeneration
        }
        (Intent::Skip, None) => Change::SetSkip(!record.skip_observations),
        (Intent::Generate | Intent::Extract, None) => {
            let extract = extract && !record.skip_observations;
            let replace = intent == Intent::Extract;
            if replace && (!extract || record.summary.is_none()) {
                return Err(INVALID);
            }
            checkpoint.generation = Some(SummaryGenerationRequest {
                request_id: checkpoint.token.clone(),
                meeting_id: record.id.clone(),
                extract_observations: extract,
                replace_observations: replace,
            });
            Change::Generate { extract, replace }
        }
        _ => return Err(INVALID),
    };
    Ok((action, checkpoint))
}
pub(super) fn perform(
    path: &Path,
    host: &dyn Host,
    before: &Arc<Record>,
    intent: Intent,
    extract: bool,
    foreign: Option<SummaryGenerationRequest>,
) -> Outcome {
    let mut outcome = Outcome {
        record: before.clone(),
        message: STALE,
        chat: false,
        foreign,
    };
    outcome.message =
        apply(path, host, &mut outcome, intent, extract).unwrap_or_else(|message| message);
    outcome
}
fn apply(
    path: &Path,
    host: &dyn Host,
    outcome: &mut Outcome,
    intent: Intent,
    extract: bool,
) -> Result<&'static str, &'static str> {
    let before = &outcome.record;
    if !crate::speakers::valid_id(&before.id) || before.status == MeetingStatus::Live {
        return Err(INVALID);
    }
    let data = bytes(path)?;
    let root = guard(&data, before).map_err(|_| STALE)?;
    if intent == Intent::Chat || intent == Intent::Check {
        if before.checkpoint != Ok(None) {
            return Err(INVALID);
        }
        if intent == Intent::Chat {
            let meeting = host.chat(&before.source)?;
            let Some(thread) = meeting.thread_id.as_deref() else {
                return Err(STALE);
            };
            if !crate::speakers::valid_id(thread)
                || before.summary != meeting.summary
                || before.skip_observations != meeting.skip_observations
            {
                return Err(STALE);
            }
            let after = approved(before, meeting)?;
            save(path, before, &after)?;
            outcome.record = Arc::new(after);
            outcome.chat = true;
            return Ok("Meeting chat opened.");
        }
        let pending = host.pending(&before.source)?;
        if pending.as_ref().is_some_and(|p| {
            p.meeting_id != before.id
                || !p.valid()
                || !crate::speakers::valid_id(&p.request_id)
                || (p.replace_observations && !p.extract_observations)
        }) {
            return Err(INVALID);
        }
        outcome.foreign = pending;
        return Ok(if outcome.foreign.is_some() {
            "An unresolved request from another client is blocking generation."
        } else {
            "No unresolved request on the server."
        });
    }
    let (action, mut checkpoint) = request(before, intent, extract, outcome.foreign.as_ref())?;
    let mut model = None;
    if let Change::Generate { extract, .. } = action {
        let prefs = preferences(&root)?;
        if extract && !prefs.0 {
            return Err(STALE);
        }
        model = prefs.1;
    }
    if before.checkpoint == Ok(None) && outcome.foreign.is_none() {
        let mut pending = before.as_ref().clone();
        pending.checkpoint = Ok(Some(checkpoint.clone()));
        commit(
            path,
            |data| {
                if matches!(action, Change::Generate { .. })
                    && preferences(&guard(data, before)?).ok() != preferences(&root).ok()
                {
                    return Err(SaveError::Conflict);
                }
                patch(data, before, &pending)
            },
            &mut false,
            || {},
        )
        .map_err(|_| "Request not saved. Nothing was sent. Reload Meetings and try again.")?;
        outcome.record = Arc::new(pending);
        outcome.foreign = None;
    }
    let current = &outcome.record;
    match host.perform(&current.source, action, &checkpoint, model) {
        Ok(meeting) => {
            let after = approved(current, meeting)?;
            save(path, current, &after)?;
            outcome.record = Arc::new(after);
            outcome.foreign = None;
            Ok("Latest meeting saved on this device.")
        }
        Err(error) => {
            if let Some(expected) = error.expected.filter(|_| outcome.foreign.is_none()) {
                checkpoint.expected = Some(expected);
                let mut pending = current.as_ref().clone();
                pending.checkpoint = Ok(Some(checkpoint));
                save(path, current, &pending)?;
                outcome.record = Arc::new(pending);
            }
            Err(error.message)
        }
    }
}
fn preferences(root: &Fields<'_>) -> Result<(bool, Option<String>), &'static str> {
    let prefs: bruhs_models::MeetingPrefs = root
        .get("meeting_prefs")
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or_default();
    let models: bruhs_models::roles::TaskModels = root
        .get("task_models")
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or_default();
    Ok((prefs.personality.extract_observations, models.summary))
}
