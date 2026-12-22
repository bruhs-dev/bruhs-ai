use super::*;

fn conflict() -> StoreError {
    StoreError::Invalid(
        "Meeting notes changed. Copy your edits before reopening the workspace.".into(),
    )
}

fn index(items: &[Value]) -> Result<HashMap<&str, &Value>, StoreError> {
    let mut records = HashMap::new();
    for item in items {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(conflict)?;
        if records.insert(id, item).is_some() {
            return Err(conflict());
        }
    }
    Ok(records)
}

fn matches(actual: Option<&Value>, expected: Option<&Value>) -> bool {
    match (actual, expected) {
        (Some(item), Some(note)) => note.as_object().is_some_and(|fields| {
            fields
                .iter()
                .all(|(key, value)| item.get(key).unwrap_or(&Value::Null) == value)
        }),
        (None, None) => true,
        _ => false,
    }
}

pub(super) fn merge(
    old: Option<&Value>,
    new: &Value,
    saved: Option<&RawValue>,
) -> Result<Box<RawValue>, StoreError> {
    let previous = old.and_then(Value::as_array);
    let next = new.as_array().ok_or_else(conflict)?;
    let before = index(previous.map_or(&[], Vec::as_slice))?;
    let after = index(next)?;
    let empty = store::raw(&Vec::<Value>::new())?;
    let raw = saved.unwrap_or(&empty);
    let values: Vec<Value> = serde_json::from_str(raw.get())?;
    let current = index(&values)?;
    let mut retained = Vec::new();
    for item in next {
        let id = item["id"].as_str().ok_or_else(conflict)?;
        let original = before.get(id).copied();
        let actual = current.get(id).copied();
        if original == Some(item) {
            if actual.is_none() {
                continue;
            }
        } else if !matches(actual, original) && !matches(actual, Some(item)) {
            return Err(conflict());
        }
        retained.push(item.clone());
    }
    for (id, original) in before {
        if !after.contains_key(id)
            && current
                .get(id)
                .is_some_and(|current| !matches(Some(current), Some(original)))
        {
            return Err(conflict());
        }
    }
    let merged = records(previous, &retained, raw)?.ok_or_else(conflict)?;
    Ok(RawValue::from_string(merged)?)
}
