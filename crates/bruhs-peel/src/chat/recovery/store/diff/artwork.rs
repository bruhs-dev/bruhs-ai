use super::{present, store, Object, ObjectEdit, StoreError, Value};
use crate::projects::art::{Artwork, Saved};
use bruhs_models::base64::STANDARD;
use std::sync::Arc;

fn encoded(mark: &Artwork) -> Value {
    match mark {
        Artwork::Emoji(text) => serde_json::json!({"emoji":text}),
        Artwork::Png(bytes) => serde_json::json!({"png":{"data":STANDARD.encode(bytes.as_ref())}}),
    }
}

pub(super) fn write(doc: String, before: &Saved, after: &Saved) -> Result<String, StoreError> {
    if Arc::ptr_eq(before, after) {
        return Ok(doc);
    }
    let root = Object::parse(&doc)?;
    let projects = present(root.get("project_defaults"))
        .map(Object::of)
        .transpose()?;
    let mut edits = ObjectEdit::new();
    let removed = before.keys().filter(|path| !after.contains_key(*path));
    for path in after.keys().chain(removed) {
        let old = before.get(path);
        let next = after.get(path);
        if old == next {
            continue;
        }
        let checkout = present(projects.as_ref().and_then(|p| p.get(path)))
            .map(Object::of)
            .transpose()?;
        let current: Option<Value> = present(checkout.as_ref().and_then(|p| p.get("artwork")))
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?;
        let desired = next.map(encoded);
        if current == desired {
            continue;
        }
        if current != old.map(encoded) {
            return Err(StoreError::Invalid(
                "Project icon changed. Reopen the workspace before editing it.".into(),
            ));
        }
        let projects = edits.merge("project_defaults");
        if let Some(mark) = desired {
            projects.merge(path).set_value("artwork", &mark)?;
        } else if checkout.is_some_and(|p| p.len() == 1) {
            projects.remove(path);
        } else {
            projects.merge(path).remove("artwork");
        }
    }
    if edits.is_empty() {
        Ok(doc)
    } else {
        store::edit_root(&doc, &edits)
    }
}
