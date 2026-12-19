use serde::{Deserialize, Serialize};

mod edit;
pub use edit::{MeetingNoteDraft, MeetingNoteEditError};

/// Why a meeting note could not be opened or created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.message())]
pub enum MeetingNoteError {
    NotFound,
    /// Several notes share the id; none is picked.
    DuplicateIdentity,
    InvalidContent,
}

impl MeetingNoteError {
    /// The user-facing sentence.
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotFound => "This local meeting note is no longer available. Return to meeting notes to choose another.",
            Self::DuplicateIdentity => "Duplicate local meeting note identities prevent opening this note safely. Original records are retained.",
            Self::InvalidContent => "Meeting notes require a title of at most 4096 bytes and a body of at most 65536 bytes.",
        }
    }
}

/// A local text note, separate from captured audio and generated summaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StoredMeetingNote")]
pub struct MeetingNote {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredMeetingNote {
    id: String,
    title: String,
    body: String,
    created_at: i64,
    updated_at: i64,
    #[serde(default)]
    recording_id: Option<String>,
}

impl TryFrom<StoredMeetingNote> for MeetingNote {
    type Error = &'static str;

    fn try_from(stored: StoredMeetingNote) -> Result<Self, Self::Error> {
        if stored.id.trim().is_empty()
            || stored.id.len() > 128
            || !Self::valid_content(&stored.title, &stored.body)
            || stored.updated_at < stored.created_at
            || !Self::valid_recording_id(stored.recording_id.as_deref())
        {
            return Err("Invalid stored meeting note.");
        }
        Ok(Self {
            id: stored.id,
            title: stored.title,
            body: stored.body,
            created_at: stored.created_at,
            updated_at: stored.updated_at,
            recording_id: stored.recording_id,
        })
    }
}

impl MeetingNote {
    pub fn valid_recording_id(id: Option<&str>) -> bool {
        id.is_none_or(|id| !id.trim().is_empty() && id.len() <= 128)
    }

    /// Exact identity lookup; ambiguous legacy records must not pick a winner.
    pub fn find_unique<'a>(notes: &'a [Self], id: &str) -> Result<&'a Self, MeetingNoteError> {
        let mut matches = notes.iter().filter(|note| note.id == id);
        let note = matches.next().ok_or(MeetingNoteError::NotFound)?;
        if matches.next().is_some() {
            return Err(MeetingNoteError::DuplicateIdentity);
        }
        Ok(note)
    }

    pub fn valid_content(title: &str, body: &str) -> bool {
        !title.trim().is_empty() && title.len() <= 4_096 && body.len() <= 65_536
    }

    pub fn new(title: String, body: String, now: i64) -> Result<Self, MeetingNoteError> {
        if !Self::valid_content(&title, &body) {
            return Err(MeetingNoteError::InvalidContent);
        }
        Ok(Self {
            id: crate::Uuid::new_v4().to_string(),
            title,
            body,
            created_at: now,
            updated_at: now,
            recording_id: None,
        })
    }
}

#[cfg(test)]
mod tests;
