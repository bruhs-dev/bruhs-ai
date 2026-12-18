//! Bounded read pages: at most [`RECORD_LIMIT`] records within a 512 KiB
//! encoded budget, with `next_offset` to resume. A record that cannot fit on
//! its own fails explicitly; nothing is truncated.
use super::{LowercaseQuery, MAX_OFFSET, MAX_QUERY_BYTES, RECORD_LIMIT};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{self, Write};

// Leave room for the response envelope, record ID and section inside 512 KiB.
const PAGE_BYTES: usize = 511 * 1024;
/// The whole-response budget of [`read_records`].
const RESPONSE_BYTES: usize = 512 * 1024;

struct BoundedJson {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for BoundedJson {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other(
                "Workspace record exceeds the page byte limit",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// An unfiltered page can skip directly through the source iterator. Keeping a
// filter that always returns true would still visit every preceding record.
pub fn read_matching_page<R, T: Serialize>(
    records: impl Iterator<Item = R>,
    unfiltered: bool,
    predicate: impl FnMut(&R) -> bool,
    project: impl FnMut(R) -> T,
    offset: usize,
) -> Result<Value, String> {
    if unfiltered {
        encode_page(records.skip(offset).map(project), offset)
    } else {
        encode_page(records.filter(predicate).skip(offset).map(project), offset)
    }
}

pub fn read_page<T: Serialize>(
    records: impl Iterator<Item = T>,
    offset: usize,
) -> Result<Value, String> {
    encode_page(records.skip(offset), offset)
}

fn encode_page<T: Serialize>(
    records: impl Iterator<Item = T>,
    offset: usize,
) -> Result<Value, String> {
    if offset > MAX_OFFSET {
        return Err("Offset is too large.".into());
    }
    let mut values = Vec::new();
    let mut remaining = PAGE_BYTES;
    let mut next_offset = None;
    for record in records {
        if values.len() == RECORD_LIMIT {
            next_offset = Some(offset + values.len());
            break;
        }
        let mut encoded = BoundedJson {
            bytes: Vec::new(),
            limit: remaining,
        };
        if let Err(error) = serde_json::to_writer(&mut encoded, &record) {
            if error.is_io() && !values.is_empty() {
                next_offset = Some(offset + values.len());
                break;
            }
            return Err("A workspace record cannot fit in one response or could not be encoded. No records were changed.".into());
        }
        remaining = remaining.saturating_sub(encoded.bytes.len() + 1);
        values.push(
            serde_json::from_slice::<Value>(&encoded.bytes)
                .map_err(|_| "A workspace record could not be decoded.")?,
        );
    }
    Ok(json!({"records": values, "next_offset": next_offset}))
}

/// Whole records of a generic domain read (Tasks, Calendar, Capture,
/// Knowledge). `query` matches the record's complete JSON encoding,
/// case-insensitively; `offset` counts matching records.
pub fn read_records<T: Serialize>(
    records: &[T],
    query: &str,
    offset: usize,
) -> Result<Value, String> {
    read_projected_records(records, query, offset, |_, _| Ok(()))
}

/// The saved format predates the distinction between logging and sending.
/// Project before matching so a search sees exactly what the agent reads.
pub fn read_inbox(
    records: &[crate::InboxConversation],
    query: &str,
    offset: usize,
) -> Result<Value, String> {
    read_projected_records(records, query, offset, |conversation, value| {
        let messages = value
            .get_mut("messages")
            .and_then(Value::as_array_mut)
            .filter(|messages| messages.len() == conversation.messages.len())
            .ok_or("The Inbox message list could not be encoded.")?;
        for (message, encoded) in conversation.messages.iter().zip(messages) {
            if message.logged_locally() {
                encoded["send_state"] = Value::from("logged_locally");
            }
        }
        Ok(())
    })
}

fn read_projected_records<T: Serialize>(
    records: &[T],
    query: &str,
    offset: usize,
    project: impl Fn(&T, &mut Value) -> Result<(), String>,
) -> Result<Value, String> {
    if query.len() > MAX_QUERY_BYTES || offset > MAX_OFFSET {
        return Err("Query or offset is too large.".into());
    }
    let query = LowercaseQuery::new(query);
    let mut matcher = query.matcher();
    let mut encoded = Vec::new();
    let mut matching = Vec::new();
    let mut skipped = 0;
    for record in records {
        // Unfiltered paging must not serialize all earlier pages on the UI thread.
        if query.is_empty() && skipped < offset {
            skipped += 1;
            continue;
        }
        let mut value =
            serde_json::to_value(record).map_err(|_| "A workspace record could not be encoded.")?;
        project(record, &mut value)?;
        if !query.is_empty() {
            encoded.clear();
            serde_json::to_writer(&mut encoded, &value)
                .map_err(|_| "A workspace record could not be encoded.")?;
            // SAFETY: the cleared buffer was written only by the successful
            // default serde_json serializer, which always emits valid UTF-8.
            // serde_json::to_string relies on the same guarantee.
            let text = unsafe { std::str::from_utf8_unchecked(&encoded) };
            if !matcher.matches(text) {
                continue;
            }
        }
        if skipped < offset {
            skipped += 1;
            continue;
        }
        matching.push(value);
        if matching.len() > RECORD_LIMIT {
            break;
        }
    }
    // Scanning is finished. Release a large normalized field before allocating
    // the final response envelope and checking its encoded size.
    drop(matcher);
    let more = matching.len() > RECORD_LIMIT;
    matching.truncate(RECORD_LIMIT);
    let result = json!({"records":matching,"next_offset":more.then_some(offset + RECORD_LIMIT)});
    if result.to_string().len() > RESPONSE_BYTES {
        return Err("Records are too large for one response. Use a more specific query.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
