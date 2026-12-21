use super::{merge, present, Object, ObjectEdit, StoreError, Value, View};
use bruhs_models::logic::project_action::ProjectAction;
use std::sync::Arc;

fn fields(items: &[ProjectAction]) -> serde_json::Result<Value> {
    let mut values = serde_json::to_value(items)?;
    if let Value::Array(items) = &mut values {
        for item in items {
            for key in ["shortcut", "preview_url"] {
                if item.get(key).is_none() {
                    item[key] = Value::Null;
                }
            }
        }
    }
    Ok(values)
}

pub(super) fn write(
    root: &Object<'_>,
    base: &View,
    next: &View,
    edit: &mut ObjectEdit,
) -> Result<(), StoreError> {
    if let Some(actions) = &next.actions {
        if base
            .actions
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, actions))
        {
            let saved = present(root.get("project_actions"))
                .map(Object::of)
                .transpose()?;
            let mut before = serde_json::Map::new();
            let mut after = serde_json::Map::new();
            for (scope, items) in actions.iter() {
                if let Some(previous) = base.actions.as_ref().and_then(|a| a.get(scope)) {
                    if previous == items {
                        continue;
                    }
                    before.insert(scope.clone(), fields(previous)?);
                }
                after.insert(scope.clone(), fields(items)?);
            }
            if !after.is_empty() {
                merge(
                    Some(&before),
                    &after,
                    saved.as_ref(),
                    edit.merge("project_actions"),
                )?;
            }
        }
    }
    if let Some(prefs) = &next.preferred {
        if base
            .preferred
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, prefs))
        {
            return Ok(());
        }
        let old = base.preferred.as_deref();
        for (scope, id) in prefs.iter() {
            if old.and_then(|p| p.get(scope)) != Some(id) {
                edit.merge("thread_preferred_scripts")
                    .set_value(scope, id)?;
            }
        }
        if let Some(old) = old {
            for scope in old.keys().filter(|scope| !prefs.contains_key(*scope)) {
                edit.merge("thread_preferred_scripts").remove(scope);
            }
        }
    }
    Ok(())
}
