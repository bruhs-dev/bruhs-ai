use super::super::PreparedMime;
use std::collections::BTreeMap;

// Reuse the canonical Gmail reader's 1 MiB inbound-header budget. The body
// must equal the bounded frozen MIME, so transport headers cannot unbound it.
pub(super) const MAX_HEADERS_BYTES: usize = 1 << 20;

fn split(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    let limit = raw.len().min(MAX_HEADERS_BYTES);
    let end = raw
        .get(..limit)?
        .windows(4)
        .position(|part| part == b"\r\n\r\n")?;
    Some((raw.get(..end)?, raw.get(end.checked_add(4)?..)?))
}

fn transport_header(name: &str) -> bool {
    matches!(
        name,
        "received"
            | "return-path"
            | "delivered-to"
            | "authentication-results"
            | "dkim-signature"
            | "arc-authentication-results"
            | "arc-message-signature"
            | "arc-seal"
            | "x-received"
            | "x-google-smtp-source"
            | "x-gm-message-state"
    )
}

fn store(headers: &mut BTreeMap<String, String>, field: Option<(String, String)>) -> Option<()> {
    if let Some((name, value)) = field {
        if !transport_header(&name) && headers.insert(name, value).is_some() {
            return None;
        }
    }
    Some(())
}

fn authored_headers(raw: &[u8]) -> Option<BTreeMap<String, String>> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut headers = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for line in text.split("\r\n") {
        if line
            .chars()
            .any(|value| value.is_control() && value != '\t')
        {
            return None;
        }
        if line.starts_with([' ', '\t']) {
            current.as_mut()?.1.push_str(line);
            continue;
        }
        store(&mut headers, current.take())?;
        let (name, value) = line.split_once(':')?;
        if name.is_empty() || !name.bytes().all(|b| (33..=126).contains(&b) && b != b':') {
            return None;
        }
        current = Some((name.to_ascii_lowercase(), value.to_owned()));
    }
    store(&mut headers, current)?;
    Some(headers)
}

pub(super) fn matches(prepared: &PreparedMime, candidate: &[u8]) -> bool {
    matches_bytes(prepared.bytes(), prepared.message_id(), candidate)
}

fn matches_bytes(original: &[u8], message_id: &str, candidate: &[u8]) -> bool {
    let Some((original_headers, original_body)) = split(original) else {
        return false;
    };
    let Some((candidate_headers, candidate_body)) = split(candidate) else {
        return false;
    };
    if original_body != candidate_body {
        return false;
    }
    let Some(original_headers) = authored_headers(original_headers) else {
        return false;
    };
    let Some(candidate_headers) = authored_headers(candidate_headers) else {
        return false;
    };
    let expected_id = format!("<{message_id}>");
    original_headers
        .get("message-id")
        .is_some_and(|value| value.trim_start_matches([' ', '\t']) == expected_id)
        && original_headers
            .get("from")
            .is_some_and(|value| !value.trim().is_empty())
        && original_headers == candidate_headers
}

#[cfg(test)]
mod tests;
