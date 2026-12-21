use super::{Deserialize, RawValue, RecordEdit};
use serde_json::value::to_raw_value;
use std::collections::BTreeMap;

type Object = BTreeMap<String, Box<RawValue>>;

fn merge(
    field: &str,
    original: Option<&RawValue>,
    next: &RawValue,
) -> serde_json::Result<Box<RawValue>> {
    if original.is_none() && field != "meeting_notes" {
        return Ok(next.to_owned());
    }
    let mut fields: Object = original
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()?
        .unwrap_or_default();
    let mut patch: Object = serde_json::from_str(next.get())?;
    if field == "meeting_notes"
        && !fields.contains_key("recording_id")
        && patch
            .get("recording_id")
            .is_some_and(|value| value.get() == "null")
    {
        patch.remove("recording_id");
    }
    fields.extend(patch);
    to_raw_value(&fields)
}

pub(super) fn encode(
    field: &str,
    raw: Option<&RawValue>,
    changes: &[RecordEdit],
) -> serde_json::Result<Vec<u8>> {
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    let mut records: Vec<Box<RawValue>> = raw
        .map(|v| serde_json::from_str(v.get()))
        .transpose()?
        .unwrap_or_default();
    let mut ids = records
        .iter()
        .map(|v| serde_json::from_str::<Identity>(v.get()).map(|r| r.id))
        .collect::<Result<Vec<_>, _>>()?;
    for RecordEdit {
        id,
        value: next,
        append,
    } in changes
    {
        let mut matches = ids.iter().enumerate().filter(|(_, k)| *k == id);
        let index = matches.next().map(|(i, _)| i);
        if matches.next().is_some() {
            return Err(serde::de::Error::custom("Duplicate agenda identity"));
        }
        match (index, next) {
            (Some(i), Some(next)) => {
                records[i] = merge(field, Some(&records[i]), next)?;
            }
            (Some(i), None) => {
                ids.remove(i);
                records.remove(i);
            }
            (None, Some(next)) => {
                let index = if *append { ids.len() } else { 0 };
                ids.insert(index, id.clone());
                records.insert(index, merge(field, None, next)?);
            }
            (None, None) => {}
        }
    }
    serde_json::to_vec(&records)
}

pub(super) fn scheduling_bytes(
    raw: Option<&RawValue>,
    prefs: &bruhs_models::SchedulingPreferences,
) -> serde_json::Result<Vec<u8>> {
    let Some(raw) = raw else {
        return serde_json::to_vec(prefs);
    };
    let mut fields: Object = serde_json::from_str(raw.get())?;
    let field = |key: &str| {
        fields.get(key).map(|v| v.get()).ok_or_else(|| {
            <serde_json::Error as serde::de::Error>::custom("Missing scheduling field")
        })
    };
    let mut focus: Object = serde_json::from_str(field("focus")?)?;
    let mut rules: Vec<Box<RawValue>> = serde_json::from_str(field("availability")?)?;
    let mut links: Vec<Box<RawValue>> = serde_json::from_str(field("links")?)?;
    if let Some(raw) = fields
        .get("conflicts")
        .filter(|_| !prefs.conflicts.is_empty())
    {
        let mut records: Vec<Box<RawValue>> = serde_json::from_str(raw.get())?;
        for raw in &mut records {
            let mut current: bruhs_models::SchedulingConflict = serde_json::from_str(raw.get())?;
            if current.resolution.is_some() {
                continue;
            }
            if let Some(next) = prefs
                .conflicts
                .iter()
                .find(|c| c.id == current.id && c.resolution.is_some())
            {
                current.resolution = next.resolution;
                if &current != next {
                    return Err(serde::de::Error::custom("Calendar conflict changed"));
                }
                let mut item: Object = serde_json::from_str(raw.get())?;
                item.insert("resolution".into(), to_raw_value(&next.resolution)?);
                *raw = to_raw_value(&item)?;
            }
        }
        fields.insert("conflicts".into(), to_raw_value(&records)?);
    }
    if let Some(new) = prefs
        .links
        .len()
        .checked_sub(links.len())
        .filter(|&n| n > 0)
    {
        let mut inserted = prefs.links[..new]
            .iter()
            .map(to_raw_value)
            .collect::<serde_json::Result<Vec<_>>>()?;
        inserted.append(&mut links);
        fields.insert("links".into(), to_raw_value(&inserted)?);
    }
    if let Some(rule) = prefs.availability.first() {
        let current = rules.first_mut().ok_or_else(|| {
            <serde_json::Error as serde::de::Error>::custom("Missing working hours")
        })?;
        let mut first: Object = serde_json::from_str(current.get())?;
        first.insert("start_minute".into(), to_raw_value(&rule.start_minute)?);
        first.insert("end_minute".into(), to_raw_value(&rule.end_minute)?);
        *current = to_raw_value(&first)?;
        fields.insert("availability".into(), to_raw_value(&rules)?);
    }
    focus.insert("enabled".into(), to_raw_value(&prefs.focus.enabled)?);
    fields.insert("focus".into(), to_raw_value(&focus)?);
    fields.insert("updated_at_ms".into(), to_raw_value(&prefs.updated_at_ms)?);
    serde_json::to_vec(&fields)
}

impl super::CopyWriter {
    pub fn save_conflict(
        &mut self,
        preferences: std::sync::Arc<bruhs_models::SchedulingPreferences>,
        remote: Option<&bruhs_models::CalendarEvent>,
        local: Option<&bruhs_ui::calendar::PersistedCalendarEvent>,
        cx: &mut peel::Context<crate::Action>,
    ) {
        if let Some(event) = remote {
            let patch = serde_json::json!({
                "title":event.title, "notes":event.notes,"start_at_ms":event.start_at_ms,
                "end_at_ms":event.end_at_ms,"updated_at":event.updated_at
            });
            self.queue_record("google_events", &event.id, Some(&patch), false);
        }
        if let Some(copy) = local {
            self.queue_record("calendar_events", &copy.id, Some(copy), true);
        }
        self.save_schedule(preferences, cx);
    }
}
