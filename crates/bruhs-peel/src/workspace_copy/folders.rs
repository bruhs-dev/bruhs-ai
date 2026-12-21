use bruhs_models::{MeetingFolder, MeetingFolderItem};
use serde_json::value::{to_raw_value, RawValue};
use std::collections::{BTreeMap, HashMap};

type Fields = BTreeMap<String, Box<RawValue>>;

pub(crate) fn encode(
    original: Option<&RawValue>,
    folders: &[MeetingFolder],
) -> serde_json::Result<Vec<u8>> {
    let old: Vec<Fields> = original
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()?
        .unwrap_or_default();
    let mut records = HashMap::new();
    for fields in old {
        let id = fields
            .get("id")
            .ok_or_else(|| <serde_json::Error as serde::de::Error>::custom("Missing folder ID"))?;
        let id: String = serde_json::from_str(id.get())?;
        if records.insert(id, fields).is_some() {
            return Err(serde::de::Error::custom("Duplicate folder ID"));
        }
    }
    let mut result = Vec::with_capacity(folders.len());
    for f in folders {
        let Some(mut fields) = records.remove(&f.id) else {
            result.push(to_raw_value(f)?);
            continue;
        };
        fields.insert("name".into(), to_raw_value(&f.name)?);
        let mut links = HashMap::<MeetingFolderItem, Vec<Box<RawValue>>>::new();
        if let Some(old) = fields.remove("items") {
            let raw: Vec<Box<RawValue>> = serde_json::from_str(old.get())?;
            for link in raw.into_iter().rev() {
                let item = serde_json::from_str(link.get())?;
                links.entry(item).or_default().push(link);
            }
        }
        if !f.items.is_empty() {
            let items = f
                .items
                .iter()
                .map(|item| {
                    links
                        .get_mut(item)
                        .and_then(Vec::pop)
                        .map_or_else(|| to_raw_value(item), Ok)
                })
                .collect::<serde_json::Result<Vec<_>>>()?;
            fields.insert("items".into(), to_raw_value(&items)?);
        }
        result.push(to_raw_value(&fields)?);
    }
    serde_json::to_vec(&result)
}
