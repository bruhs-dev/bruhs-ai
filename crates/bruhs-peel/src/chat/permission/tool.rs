use super::{Delivery, Respond};
use bruhs_models::{
    logic::user_question,
    mobile::{text_slice, MobileDecision, MobilePermission, REQUEST_BYTES, TEXT_BYTES},
    reactive::sensitive_webhook_field,
    secrets::review_text,
};
use serde_json::Value;

#[cfg(test)]
mod tests;

const UNAVAILABLE: &str = "Review the full tool input on your computer.";

fn laptop_only(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, v)| {
            sensitive_webhook_field(key) || review_text(key) != *key || laptop_only(v)
        }),
        Value::Array(items) => items.iter().any(laptop_only),
        Value::String(text) => text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t' | '\r')),
        _ => false,
    }
}

fn input(pretty: Option<&str>) -> Option<(String, bool)> {
    let Some(pretty) = pretty.filter(|text| text.len() <= REQUEST_BYTES) else {
        return Some((UNAVAILABLE.into(), false));
    };
    let value: Value = serde_json::from_str(pretty).ok()?;
    if !value.is_object() || laptop_only(&value) {
        return None;
    }
    let compact = serde_json::to_string(&value).ok()?;
    if compact.len() > TEXT_BYTES {
        return Some((UNAVAILABLE.into(), false));
    }
    if pretty != compact && pretty != serde_json::to_string_pretty(&value).ok()? {
        return None;
    }
    let visible = review_text(&compact);
    let safe = visible == compact && !value.as_object()?.is_empty();
    let (prefix, next) = text_slice(&visible, 0, TEXT_BYTES).ok()?;
    Some((prefix.to_owned(), safe && next.is_none()))
}

pub(super) fn project(
    id: &str,
    generation: u64,
    hash: &str,
    tool: &str,
    pretty: Option<&str>,
) -> Option<MobilePermission> {
    if id.is_empty()
        || id.len() > 128
        || id.trim() != id
        || review_text(id) != id
        || hash.len() != 64
        || !hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        || tool == user_question::TOOL_NAME
    {
        return None;
    }
    let (name, more) = text_slice(tool, 0, 128).ok()?;
    if name.trim().is_empty() || sensitive_webhook_field(name) {
        return None;
    }
    let visible = review_text(name);
    let safe_name = more.is_none() && name == visible && name.trim() == name;
    let (input, complete) = input(pretty)?;
    Some(MobilePermission {
        request_id: id.to_owned(),
        turn_generation: generation,
        tool: text_slice(&visible, 0, 128).ok()?.0.to_owned(),
        input,
        review_hash: hash.to_owned(),
        can_allow: safe_name && complete,
    })
}

pub(super) fn respond(
    review: &MobilePermission,
    decision: MobileDecision,
    deliver: &Respond<bool>,
) -> Option<Delivery> {
    let allow = decision == MobileDecision::Allow;
    if allow && !review.can_allow {
        return None;
    }
    let deliver = deliver.clone();
    Some(Box::pin(async move { deliver(allow).await }))
}
