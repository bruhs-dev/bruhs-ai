//! Preserve the audit JSON layout while keeping only one row's Value tree live.
use bruhs_models::AutomationState;
use serde::ser::{Error as _, SerializeMap};
use serde::{Serialize, Serializer};
use serde_json::json;

struct Canonical<'a, T>(&'a T);

impl<T: Serialize> Serialize for Canonical<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde_json::to_value(self.0)
            .map_err(S::Error::custom)?
            .serialize(serializer)
    }
}

struct Rows<'a, T>(&'a [T]);

impl<T: Serialize> Serialize for Rows<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(Canonical))
    }
}

struct Audit<'a>(&'a AutomationState);

impl Serialize for Audit<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Use the same key order as the previous json! object, including when
        // serde_json's preserve_order feature is selected by a caller.
        let layout = json!({"permissions":null,"workflows":null,"jobs":null,"audit":null});
        let mut map = serializer.serialize_map(Some(4))?;
        for key in layout.as_object().expect("fixed audit object").keys() {
            match key.as_str() {
                "permissions" => map.serialize_entry(key, &Canonical(&self.0.permissions))?,
                "workflows" => map.serialize_entry(key, &Rows(&self.0.workflows))?,
                "jobs" => map.serialize_entry(key, &Rows(&self.0.jobs))?,
                "audit" => map.serialize_entry(key, &Rows(&self.0.audit))?,
                _ => unreachable!("fixed audit key"),
            }
        }
        map.end()
    }
}

pub(super) fn encode(
    state: &AutomationState,
    mut buffer: Vec<u8>,
) -> Result<String, serde_json::Error> {
    buffer.clear();
    let mut serializer = serde_json::Serializer::pretty(&mut buffer);
    Audit(state).serialize(&mut serializer)?;
    // SAFETY: serde_json's serializer emits only valid UTF-8, including escaped
    // string data. The cleared buffer contains only this completed JSON output.
    Ok(unsafe { String::from_utf8_unchecked(buffer) })
}

#[cfg(test)]
mod tests;
