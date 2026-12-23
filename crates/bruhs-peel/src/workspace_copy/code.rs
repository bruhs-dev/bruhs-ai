use super::{HashMap, RawValue};

pub(super) fn patch(
    prefs: &crate::chat::CodePreferences,
    fields: &HashMap<String, &RawValue>,
    mut add: impl FnMut(&str, Vec<u8>),
) -> serde_json::Result<()> {
    add(
        "clone_host_folders",
        serde_json::to_vec(&prefs.clone_host_folders)?,
    );
    add(
        "project_start_folder",
        serde_json::to_vec(&prefs.start_folder())?,
    );
    let mut maintenance = fields
        .get("maintenance")
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
        .and_then(|value| match value {
            serde_json::Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    maintenance.insert("auto_pull".into(), prefs.auto_pull.into());
    add("maintenance", serde_json::to_vec(&maintenance)?);
    Ok(())
}
