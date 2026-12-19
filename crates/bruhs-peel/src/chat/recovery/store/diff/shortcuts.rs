use super::{keys, present, store, Object, ObjectEdit, Patch, RawValue, StoreError};
use bruhs_models::logic::keybindings::Keybinding;
use std::collections::{HashMap, VecDeque};

pub(super) fn write(
    root: &Object<'_>,
    rules: &[Keybinding],
    edit: &mut ObjectEdit,
) -> Result<(), StoreError> {
    let saved = present(root.get("keybindings"));
    let legacy = present(root.get(keys::PEEL))
        .map(Object::of)
        .transpose()?
        .and_then(|blob| present(blob.get(keys::root::SHORTCUTS)));
    if let Some(raw) = saved.or(legacy) {
        edit.set_value("keybindings", &records(raw, rules)?)?;
    } else {
        edit.set_value("keybindings", &rules)?;
    }
    edit.set_value("keybinding_schema", &1)?;
    if legacy.is_some() {
        edit.merge(keys::PEEL).remove(keys::root::SHORTCUTS);
    }
    Ok(())
}

fn identity(rule: &Keybinding) -> (&str, &str, Option<&str>) {
    (&rule.command, &rule.key, rule.when.as_deref())
}

fn records(saved: &RawValue, rules: &[Keybinding]) -> Result<Vec<Box<RawValue>>, StoreError> {
    let rows: Vec<&RawValue> = serde_json::from_str(saved.get())?;
    let old: Vec<Keybinding> = rows
        .iter()
        .map(|raw| serde_json::from_str(raw.get()))
        .collect::<Result<_, _>>()?;
    let mut exact = HashMap::new();
    for (index, rule) in old.iter().enumerate() {
        exact
            .entry(identity(rule))
            .or_insert_with(VecDeque::new)
            .push_back(index);
    }
    let mut used = vec![false; old.len()];
    let matches = rules
        .iter()
        .map(|rule| {
            let index = exact.get_mut(&identity(rule))?.pop_front()?;
            used[index] = true;
            Some(index)
        })
        .collect::<Vec<_>>();
    let mut remaining = HashMap::new();
    for (index, rule) in old.iter().enumerate() {
        if !used[index] {
            remaining
                .entry(&rule.command)
                .or_insert_with(VecDeque::new)
                .push_back(rows[index]);
        }
    }
    rules
        .iter()
        .zip(matches)
        .map(|(rule, index)| {
            if let Some(index) = index {
                return Ok(rows[index].to_owned());
            }
            let Some(row) = remaining
                .get_mut(&rule.command)
                .and_then(VecDeque::pop_front)
            else {
                return store::raw(rule);
            };
            let mut edit = ObjectEdit::new();
            edit.set_value("key", &rule.key)?;
            if let Some(when) = &rule.when {
                edit.set_value("when", when)?;
            } else {
                edit.remove("when");
            }
            let mut patch = Patch::new(row.get());
            patch.object(&Object::of(row)?, &edit)?;
            Ok(RawValue::from_string(patch.finish()?)?)
        })
        .collect()
}

#[cfg(test)]
mod tests;
