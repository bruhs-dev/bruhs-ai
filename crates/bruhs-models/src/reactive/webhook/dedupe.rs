use super::{sensitive_webhook_field, WebhookMetadata};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Days Bruhs remembers an accepted run-once key: 16, the longest repeat any
/// supported sender can make plus the relay's hold.
///
/// - Stripe lets an operator resend an event from the Dashboard for up to 15
///   days after it was created (<https://docs.stripe.com/webhooks>), and asks
///   receivers to log processed event IDs and skip repeats.
/// - GitHub Enterprise Server redelivers within 7 days, and github.com within 3.
/// - Bruhs's relay mailbox can hold a request for up to 24 more hours while
///   this computer is offline.
///
/// 15 days plus 1 covers all of them. Keys remembered by an earlier build keep
/// the expiry they were saved with.
pub const RUN_ONCE_DAYS: u32 = 16;

/// [`RUN_ONCE_DAYS`] in milliseconds.
pub const RUN_ONCE_MS: i64 = 16 * 24 * 60 * 60 * 1000;

/// Shortest collapse wait. The reactive worker closes waits once a second.
///
/// Known downgrade limit: builds before the 1 second minimum accepted 10 to
/// 3600 seconds, so they reject a saved wait of 1 to 9 seconds.
pub const COLLAPSE_WAIT_MIN_SECONDS: u32 = 1;

/// Longest collapse wait: one hour, the same ceiling as Hookdeck's de-duplication window.
pub const COLLAPSE_WAIT_MAX_SECONDS: u32 = 3600;

/// Collapse wait used when a collapse key is set and the wait is left empty.
pub const DEFAULT_COLLAPSE_WAIT_SECONDS: u32 = 120;

/// Shown when the collapse wait is not a whole number in range.
pub const COLLAPSE_WAIT_ERROR: &str = "Enter a collapse wait of 1 to 3600 whole seconds.";

/// How a webhook task recognizes repeated and superseded requests.
///
/// A collapse key works like Firebase's `collapse_key` and APNs's
/// `apns-collapse-id`: of the requests that share a key during the wait, only
/// the newest runs. Saved tasks keep the wire names `coalesce_key` and
/// `coalesce_window_seconds`, so every build reads the same field.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebhookDedupe {
    pub replay_key: String,
    #[serde(rename = "coalesce_key")]
    pub collapse_key: String,
    #[serde(rename = "coalesce_window_seconds")]
    pub collapse_wait_seconds: Option<u32>,
}

impl WebhookDedupe {
    pub fn uses_request_keys(&self) -> bool {
        !self.replay_key.is_empty() || !self.collapse_key.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        !self.uses_request_keys() && self.collapse_wait_seconds.is_none()
    }

    pub fn validate(&self) -> Result<(), String> {
        for (label, template) in [
            ("run-once key", &self.replay_key),
            ("collapse key", &self.collapse_key),
        ] {
            if !template.is_empty()
                && (template.len() > 4096 || !visit_template(template, |_, _| true))
            {
                return Err(format!(
                    "Write the {label} with a request field in double braces, such as {{{{body.id}}}}."
                ));
            }
        }
        if self
            .collapse_wait_seconds
            .is_some_and(|s| !(COLLAPSE_WAIT_MIN_SECONDS..=COLLAPSE_WAIT_MAX_SECONDS).contains(&s))
        {
            return Err(COLLAPSE_WAIT_ERROR.into());
        }
        Ok(())
    }
}

/// Stream template pieces so repeating a large body placeholder never builds a giant string.
fn visit_template(template: &str, mut visit: impl FnMut(&str, bool) -> bool) -> bool {
    let mut rest = template;
    let mut found = false;
    while let Some((literal, tail)) = rest.split_once("{{") {
        let Some((expr, next)) = tail.split_once("}}") else {
            return false;
        };
        let expr = expr.trim();
        let mut path = expr.split('.');
        let root = path.next().unwrap_or_default();
        if literal.contains("}}")
            || !matches!(root, "request" | "headers" | "query" | "body")
            || (root == "request" && expr != root)
            || path.clone().count() > 32
            || path.any(|p| {
                p.is_empty() || p.contains(['{', '}']) || p.chars().any(char::is_whitespace)
            })
            || !visit(literal, false)
            || !visit(expr, true)
        {
            return false;
        }
        found = true;
        rest = next;
    }
    found && !rest.contains("}}") && visit(rest, false)
}

pub(super) fn body_field(value: &Value, path: &[&str]) -> Option<Value> {
    let Some((part, tail)) = path.split_first() else {
        return Some(value.clone());
    };
    let key = part.strip_suffix("[]").unwrap_or(part);
    let child = if *part == "[]" {
        value // Older bruhs filters also accept a separate wildcard segment.
    } else if let Value::Array(items) = value {
        if *part == "length" {
            return tail.is_empty().then(|| Value::from(items.len()));
        }
        let index = key.parse::<usize>().ok()?;
        if index.to_string() != key {
            return None;
        }
        items.get(index)?
    } else {
        value.get(key)?
    };
    if !part.ends_with("[]") {
        return body_field(child, tail);
    }
    let mut values = Vec::new();
    for item in child.as_array()? {
        if let Some(v) = body_field(item, tail) {
            match v {
                Value::Array(array) if tail.iter().any(|p| p.ends_with("[]")) => {
                    values.extend(array)
                }
                v => values.push(v),
            }
        }
    }
    Some(Value::Array(values))
}

pub(super) fn request_value(
    expression: &str,
    payload: &Value,
    request: &WebhookMetadata,
) -> Option<String> {
    let (root, path) = expression.split_once('.').unwrap_or((expression, ""));
    let raw = || {
        request
            .body_text()
            .map_or_else(|| payload.to_string(), |text| text.into_owned())
    };
    let json = match root {
        "body" if expression == root => return Some(raw()),
        "body" => body_field(payload, &path.split('.').collect::<Vec<_>>())?,
        "headers" if expression != root => {
            return Some(request.headers.get(&path.to_ascii_lowercase())?.join(", "))
        }
        "query" if expression != root => return request.query.get(path)?.first().cloned(),
        "headers" | "query" => {
            let headers = root == "headers";
            let fields = if headers {
                &request.headers
            } else {
                &request.query
            };
            Value::Object(
                fields
                    .iter()
                    .filter_map(|(k, v)| {
                        let val = if sensitive_webhook_field(k) {
                            "[redacted]".into()
                        } else if headers {
                            v.join(", ")
                        } else {
                            v.last()?.clone()
                        };
                        Some((k.clone(), Value::String(val)))
                    })
                    .collect(),
            )
        }
        "request" if expression == "request" => {
            let uri = request.uri.as_deref().unwrap_or("/");
            let mut text = String::from("POST ");
            if let Some((path, query)) = uri.split_once('?') {
                text.push_str(path);
                text.push('?');
                for (i, pair) in query.split('&').enumerate() {
                    if i != 0 {
                        text.push('&');
                    }
                    if let Some((name, _)) = pair.split_once('=') {
                        let name_to_decode = name.replace('+', " ");
                        let decoded = percent_encoding::percent_decode_str(&name_to_decode)
                            .decode_utf8_lossy();
                        if sensitive_webhook_field(&decoded) {
                            text.push_str(name);
                            text.push_str("=[redacted]");
                            continue;
                        }
                    }
                    text.push_str(pair);
                }
            } else {
                text.push_str(uri);
            }
            text.push('\n');
            for (name, values) in &request.headers {
                let value = if sensitive_webhook_field(name) {
                    "[redacted]".into()
                } else {
                    values.join(", ")
                };
                text.push_str(&format!("{name}: {value}\n"));
            }
            text.push('\n');
            text.push_str(&raw());
            return Some(text);
        }
        _ => return None,
    };
    match json {
        Value::Null => None,
        Value::String(s) => Some(s),
        value => serde_json::to_string_pretty(&value).ok(),
    }
}

pub fn webhook_key_hash(
    template: &str,
    payload: &Value,
    request: &WebhookMetadata,
) -> Option<Vec<u8>> {
    let mut digest = Sha256::new();
    let valid = visit_template(template, |text, placeholder| {
        if placeholder {
            let Some(value) = request_value(text, payload, request).filter(|v| !v.is_empty())
            else {
                return false;
            };
            digest.update(value.as_bytes());
        } else {
            digest.update(text.as_bytes());
        }
        true
    });
    valid.then(|| digest.finalize().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_templates_resolve_each_placeholder_and_skip_incomplete_keys() {
        let request = WebhookMetadata {
            headers: [("delivery-id".into(), vec!["abc".into()])].into(),
            query: [("lane".into(), vec!["alpha".into(), "beta".into()])].into(),
            raw_body: Some("{ \"id\": 1 }".into()),
            ..Default::default()
        };
        let body = json!({"id":1,"items":[{"id":2},{},{"id":3}],"empty":""});
        let key = |t| webhook_key_hash(t, &body, &request);
        let hash = |s: &str| Some(Sha256::digest(s.as_bytes()).to_vec());
        assert_eq!(
            key("{{headers.Delivery-ID}}/{{ query.lane }}/{{body.id}}"),
            hash("abc/alpha/1")
        );
        assert_eq!(key("{{body.items[].id}}"), hash("[\n  2,\n  3\n]"));
        assert_eq!(key("{{body}}"), hash("{ \"id\": 1 }"));
        for template in [
            "fixed",
            "{{body.absent}}",
            "prefix{{body.empty}}",
            "{{request.part}}",
            "{{body.id",
            "{{unknown}}",
        ] {
            assert_eq!(key(template), None, "{template}");
        }
        assert!(WebhookDedupe {
            replay_key: "constant".into(),
            ..Default::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn collapse_wait_accepts_one_second_to_one_hour_and_every_earlier_value() {
        let check = |n| {
            WebhookDedupe {
                collapse_wait_seconds: Some(n),
                ..Default::default()
            }
            .validate()
        };
        for n in [1, 9, 10, DEFAULT_COLLAPSE_WAIT_SECONDS, 3599, 3600] {
            assert_eq!(check(n), Ok(()), "{n}");
        }
        for n in [0, 3601, u32::MAX] {
            assert_eq!(check(n), Err(COLLAPSE_WAIT_ERROR.to_owned()), "{n}");
        }
        assert!(COLLAPSE_WAIT_ERROR.contains(&format!(
            "{COLLAPSE_WAIT_MIN_SECONDS} to {COLLAPSE_WAIT_MAX_SECONDS} "
        )));
        let saved: WebhookDedupe = serde_json::from_str(
            r#"{"replay_key":"{{body.id}}","coalesce_key":"{{body.group}}","coalesce_window_seconds":10}"#,
        )
        .unwrap();
        assert_eq!(saved.validate(), Ok(()));
        assert_eq!(saved.collapse_wait_seconds, Some(10));
        assert_eq!(saved.collapse_key, "{{body.group}}");
        let written = serde_json::to_value(&saved).unwrap();
        assert_eq!(written["coalesce_key"], "{{body.group}}");
        assert_eq!(written["coalesce_window_seconds"], 10);
    }

    #[test]
    fn run_once_window_covers_sender_retries_and_the_relay_hold() {
        let stripe_dashboard_resend_days = 15;
        let relay_mailbox_hold_days = 1;
        assert_eq!(
            RUN_ONCE_DAYS,
            stripe_dashboard_resend_days + relay_mailbox_hold_days
        );
        assert_eq!(RUN_ONCE_MS, i64::from(RUN_ONCE_DAYS) * 86_400_000);
        let error = WebhookDedupe {
            collapse_key: "constant".into(),
            ..Default::default()
        }
        .validate()
        .unwrap_err();
        assert!(error.starts_with("Write the collapse key"), "{error}");
    }
}
