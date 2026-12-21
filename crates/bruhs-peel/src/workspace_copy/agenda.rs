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
