//! Bounded, content-addressed view synchronization. Only feed this module
//! data the peer is currently allowed to read. A cursor never grants access.
mod checkpoint;
pub use checkpoint::Checkpoint;
mod receive;
pub use receive::{follow, receive, receive_response};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

pub const PROJECT_LIMIT: usize = 2 * 1024 * 1024;
pub const EVENT: &str = "bruhs-view-v1";
pub const CURSOR: &str = "x-bruhs-view";

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Update {
    Reset {
        text: String,
        id: String,
    },
    Splice {
        base: String,
        keep: usize,
        tail: usize,
        text: String,
        id: String,
    },
    /// Shift a JSON string viewport up and append new rows. Both lengths
    /// and appended text refer to JSON-escaped UTF-8 inside the quotes.
    Scroll {
        base: String,
        skip: usize,
        text: String,
        id: String,
    },
    Current {
        id: String,
    },
    Revoked,
    Retry,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Gap,
    Oversize,
    Revoked,
    Retry,
}

#[derive(Default, Clone)]
pub struct View {
    text: String,
    id: String,
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn quoted(text: &str) -> Option<&str> {
    text.strip_prefix('"')?.strip_suffix('"')
}

impl View {
    // Bound the number of candidate shifts even for repetitive, hostile output.
    // An escaped literal backslash can produce a false row boundary. Only
    // reuse bytes if the complete overlapping part matches exactly.
    fn scroll(&self, next: &Self, retain: usize) -> Option<Update> {
        let old = quoted(&self.text)?;
        let new = quoted(&next.text)?;
        for (offset, _) in old.match_indices(r"\n").take(16) {
            let skip = offset + 2;
            let rest = &old[skip..];
            if rest.len() < 128 || rest.len() <= retain {
                break;
            }
            if let Some(text) = new.strip_prefix(rest).filter(|s| s.starts_with(r"\n")) {
                return Some(Update::Scroll {
                    base: self.id.clone(),
                    skip,
                    text: text.into(),
                    id: next.id.clone(),
                });
            }
        }
        None
    }

    pub fn cursor(&self) -> &str {
        &self.id
    }

    pub fn encode(value: &impl Serialize, limit: usize) -> Result<Self, Error> {
        let text = serde_json::to_string(value).map_err(|_| Error::Invalid)?;
        if text.len() > limit {
            return Err(Error::Oversize);
        }
        Ok(Self {
            id: hash(&text),
            text,
        })
    }

    /// No history is needed on the host after a restart. An exact match
    /// confirms the client's view. Every other unknown base gets a reset.
    pub fn initial(&self, cursor: &str) -> Update {
        if self.id == cursor && !cursor.is_empty() {
            Update::Current {
                id: self.id.clone(),
            }
        } else {
            Update::Reset {
                text: self.text.clone(),
                id: self.id.clone(),
            }
        }
    }

    pub fn change(&self, next: &Self) -> Option<Update> {
        if self.id == next.id {
            return None;
        }
        let a = &self.text;
        let b = &next.text;
        let mut keep = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
        while !b.is_char_boundary(keep) || !a.is_char_boundary(keep) {
            keep -= 1
        }
        let mut tail = a[keep..]
            .bytes()
            .rev()
            .zip(b[keep..].bytes().rev())
            .take_while(|(x, y)| x == y)
            .count();
        while !b.is_char_boundary(b.len() - tail) || !a.is_char_boundary(a.len() - tail) {
            tail -= 1
        }
        if let Some(scroll) = self.scroll(next, keep + tail) {
            return Some(scroll);
        }
        if self.id.is_empty() || keep + tail < 128 {
            return Some(next.initial(""));
        }
        Some(Update::Splice {
            base: self.id.clone(),
            keep,
            tail,
            text: b[keep..b.len() - tail].into(),
            id: next.id.clone(),
        })
    }

    /// Advance only after digest, shape, size and view identity checks succeed.
    pub fn apply<T: DeserializeOwned>(
        &mut self,
        update: Update,
        limit: usize,
        valid: impl FnOnce(&T) -> bool,
    ) -> Result<Option<T>, Error> {
        let (text, id) = match update {
            Update::Current { id } if id == self.id && !id.is_empty() => return Ok(None),
            Update::Current { .. } => return Err(Error::Gap),
            Update::Revoked => {
                *self = Self::default();
                return Err(Error::Revoked);
            }
            Update::Retry => return Err(Error::Retry),
            Update::Reset { text, id } => (text, id),
            Update::Scroll {
                base,
                skip,
                text,
                id,
            } => {
                if base.is_empty() || self.id != base {
                    return Err(Error::Gap);
                }
                let old = quoted(&self.text).ok_or(Error::Invalid)?;
                if !old.get(..skip).is_some_and(|s| s.ends_with(r"\n")) || !text.starts_with(r"\n")
                {
                    return Err(Error::Invalid);
                }
                let rest = &old[skip..];
                if rest.len().saturating_add(text.len()).saturating_add(2) > limit {
                    return Err(Error::Oversize);
                }
                (format!("\"{rest}{text}\""), id)
            }
            Update::Splice {
                base,
                keep,
                tail,
                text,
                id,
            } => {
                if base.is_empty()
                    || self.id != base
                    || keep > self.text.len()
                    || tail > self.text.len() - keep
                {
                    return Err(Error::Gap);
                }
                if keep + tail > limit || text.len() > limit - keep - tail {
                    return Err(Error::Oversize);
                }
                let left = self.text.get(..keep).ok_or(Error::Invalid)?;
                let right = self
                    .text
                    .get(self.text.len() - tail..)
                    .ok_or(Error::Invalid)?;
                ([left, &text, right].concat(), id)
            }
        };
        if text.len() > limit {
            return Err(Error::Oversize);
        }
        if hash(&text) != id {
            return Err(Error::Gap);
        }
        let value = serde_json::from_str(&text).map_err(|_| Error::Invalid)?;
        if !valid(&value) {
            return Err(Error::Invalid);
        }
        *self = Self { text, id };
        Ok(Some(value))
    }
}

/// The v1 wire format uses a single JSON data line per SSE event. Heartbeats
/// are comments. The bound applies to each frame, including partial reads.
#[derive(Default)]
pub struct Decoder {
    line: Vec<u8>,
    named: bool,
    data: Option<Update>,
    size: usize,
}
impl Decoder {
    pub fn feed(
        &mut self,
        chunk: &[u8],
        limit: usize,
        mut emit: impl FnMut(Update) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for piece in chunk.split_inclusive(|b| *b == b'\n') {
            self.size = self.size.saturating_add(piece.len());
            if self.size > limit.saturating_mul(2).saturating_add(1024) {
                return Err(Error::Oversize);
            }
            self.line.extend_from_slice(piece);
            if !piece.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)
                .map_err(|_| Error::Invalid)?
                .trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                match (self.named, self.data.take()) {
                    (true, Some(data)) => emit(data)?,
                    (false, None) => {}
                    _ => return Err(Error::Invalid),
                }
                self.size = 0;
                self.named = false;
            } else if let Some(name) = line.strip_prefix("event:") {
                if self.named || name.trim() != EVENT {
                    return Err(Error::Invalid);
                }
                self.named = true;
            } else if let Some(value) = line.strip_prefix("data:") {
                if self.data.is_some() {
                    return Err(Error::Invalid);
                }
                self.data = Some(serde_json::from_str(value).map_err(|_| Error::Invalid)?);
            } else if !line.starts_with(':') {
                return Err(Error::Invalid);
            }
            self.line.clear();
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_sync_unicode_rewrites_and_truncated_frames() {
        let mut rx = View::default();
        let mut tx = View::default();
        for s in ["🙂", "🙃", "答案", "", "x\nq", "x\nq"] {
            let expected = format!("{}{}{}", "å".repeat(100), s, "終".repeat(20));
            let next = View::encode(&expected, 512).unwrap();
            if let Some(change) = tx.change(&next) {
                let frame = format!(
                    ": pulse\r\n\r\nevent: {EVENT}\r\ndata: {}\r\n\r\n",
                    serde_json::to_string(&change).unwrap()
                );
                let mut d = Decoder::default();
                let mut applied = 0;
                for part in frame.as_bytes().chunks(1) {
                    d.feed(part, 512, |e| {
                        assert_eq!(
                            rx.apply::<String>(e, 512, |_| true)?.as_ref(),
                            Some(&expected)
                        );
                        applied += 1;
                        Ok(())
                    })
                    .unwrap();
                }
                assert_eq!(applied, 1);
            }
            assert_eq!(rx.cursor(), next.cursor());
            assert_eq!(
                rx.apply::<String>(next.initial(rx.cursor()), 512, |_| true),
                Ok(None)
            );
            tx = next;
        }
    }

    #[test]
    fn remote_sync_scroll_keeps_escaped_unicode_rows_and_checks_offsets() {
        let rows = "你好\\n\"🏁".repeat(30);
        let mut client = View::encode(&format!("first\n{rows}"), 1024).unwrap();
        let expected = format!("{rows}\nnew");
        let next = View::encode(&expected, 1024).unwrap();
        let update = client.change(&next).unwrap();
        assert!(matches!(update, Update::Scroll { .. }));
        for skip in [usize::MAX, 0, 8] {
            let bad = Update::Scroll {
                base: client.id.clone(),
                skip,
                text: "\\nnew".into(),
                id: next.id.clone(),
            };
            assert!(client.apply::<String>(bad, 1024, |_| true).is_err());
        }
        assert_eq!(
            client.apply::<String>(update, 1024, |_| true),
            Ok(Some(expected))
        );
    }

    #[test]
    fn remote_sync_rejects_malformed_stale_and_untrusted_bases() {
        let mut v = View::encode(&"a".repeat(200), 512).unwrap();
        let before = v.cursor().to_owned();
        let next = View::encode(&"a".repeat(210), 512).unwrap();
        assert_eq!(
            v.apply::<String>(v.change(&next).unwrap(), 512, |_| false),
            Err(Error::Invalid)
        );
        assert_eq!(v.cursor(), before);
        for keep in [usize::MAX, 150] {
            let x = Update::Splice {
                base: before.clone(),
                keep,
                tail: 100,
                text: String::new(),
                id: String::new(),
            };
            assert_eq!(v.apply::<String>(x, 512, |_| true), Err(Error::Gap));
        }
        assert_eq!(
            v.apply::<String>(next.initial(""), 12, |_| true),
            Err(Error::Oversize)
        );
        let mut decoder = Decoder::default();
        decoder
            .feed(
                b"event: bruhs-view-v1\ndata: {\"kind\":\"retry\"}\n",
                512,
                |_| panic!(),
            )
            .unwrap();
        assert_eq!(
            decoder.feed(&[b'x'; 2200], 512, |_| panic!()),
            Err(Error::Oversize)
        );
        assert_eq!(
            v.apply::<String>(Update::Revoked, 512, |_| true),
            Err(Error::Revoked)
        );
        assert_eq!(v.cursor(), "");
    }
}
