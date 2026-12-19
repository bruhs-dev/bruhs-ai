use crate::Uuid;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    /// Capture in flight; transcript is being appended live.
    Live,
    /// Capture stopped cleanly; final transcript present.
    #[default]
    Ended,
    /// Capture died (daemon crash, disk error). Partial transcript preserved.
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Speaker {
    pub id: String,
    /// "Me" | "Speaker 1" | user-edited.
    pub label: String,
    pub person_id: Option<String>,
    /// Bruhs color token used for this speaker's transcript bubbles.
    pub color: Option<String>,
}

impl Speaker {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            label: label.into(),
            person_id: None,
            color: None,
        }
    }
}

/// One transcribed snippet within a meeting. Times are relative to the
/// meeting's `started_at_ms` so segments don't need re-anchoring if the
/// containing Meeting's start is corrected.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptSegment {
    pub id: String,
    pub meeting_id: String,
    pub speaker_id: Option<String>,
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    /// A supported confidence estimate, or [`Self::UNKNOWN_CONFIDENCE`].
    /// Unknown is `null` on the wire; legacy numeric scores remain readable.
    #[serde(with = "transcript_confidence")]
    pub confidence: f32,
    /// True while Whisper is still producing this segment; replaced once
    /// the final pass completes. UI renders `partial: true` segments with
    /// reduced opacity.
    pub partial: bool,
    /// Cosine similarity of this segment's embedding to its assigned cluster's
    /// centroid, written by `subdiarize::assign_subspeakers`. None when
    /// subdiarization was skipped or the segment belongs to "me".
    /// Serialized with `#[serde(default)]` for backward compatibility with
    /// existing JSONL that predates Voice ID v2.
    #[serde(default)]
    pub speaker_confidence: Option<f32>,
}

impl TranscriptSegment {
    /// Internal unknown marker, serialized as `null` rather than a probability.
    pub const UNKNOWN_CONFIDENCE: f32 = -1.0;

    pub fn time_label(&self) -> String {
        let seconds = self.start_ms / 1_000;
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }

    /// Summaries can paraphrase. Link only a distinctive, unique verbatim
    /// excerpt so an inferred decision never points at unrelated evidence.
    pub fn find_excerpt<'a>(segments: &'a [Self], quote: &str) -> Option<(usize, &'a Self)> {
        let quote = quote.trim().to_lowercase();
        if quote.split_whitespace().count() < 4 {
            return None;
        }
        let mut matches = segments.iter().enumerate().filter(|(_, segment)| {
            !segment.partial && segment.text.to_lowercase().contains(&quote)
        });
        let found = matches.next()?;
        matches.next().is_none().then_some(found)
    }
}

mod transcript_confidence {
    use super::TranscriptSegment;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
        if *value == TranscriptSegment::UNKNOWN_CONFIDENCE {
            return Option::<f32>::None.serialize(serializer);
        }
        if !value.is_finite() || !(0.0..=1.0).contains(value) {
            return Err(serde::ser::Error::custom(
                "transcript confidence must be unknown or a finite probability in [0, 1]",
            ));
        }
        value.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
        match Option::<f32>::deserialize(deserializer)? {
            None => Ok(TranscriptSegment::UNKNOWN_CONFIDENCE),
            Some(value) if value.is_finite() && (0.0..=1.0).contains(&value) => Ok(value),
            Some(_) => Err(serde::de::Error::custom(
                "transcript confidence must be null or a finite probability in [0, 1]",
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActionItem {
    pub text: String,
    pub assignee_person_id: Option<String>,
    /// Free-form, e.g. `"by Friday"`.
    pub due_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Topic {
    pub title: String,
    pub bullets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeetingSummary {
    pub tldr: String,
    pub action_items: Vec<ActionItem>,
    pub decisions: Vec<String>,
    pub topics: Vec<Topic>,
    /// Model identifier that produced the summary, e.g. `"claude-opus-4-7"`.
    /// Populated by the caller after deserialization; absent from LLM output.
    #[serde(default)]
    pub generated_by: String,
    /// Unix-ms timestamp when the summary was produced; populated by caller.
    #[serde(default)]
    pub generated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    pub started_at_ms: f64,
    pub ended_at_ms: Option<f64>,
    pub status: MeetingStatus,
    pub calendar_event_id: Option<String>,
    /// Absolute local filesystem path to the captured audio. NEVER sent
    /// over the wire to remote services.
    pub audio_path: Option<String>,
    pub language: Option<String>,
    #[serde(default)]
    pub speakers: Vec<Speaker>,
    pub summary: Option<MeetingSummary>,
    pub thread_id: Option<String>,
    /// When true, the summarization step skips the per_person_observations
    /// prompt section for this meeting regardless of the global
    /// `extract_observations` toggle. Defaults to false.
    #[serde(default)]
    pub skip_observations: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Meeting {
    /// Build a fresh Meeting record in `Live` status. `started_at_ms` is
    /// the caller's responsibility — usually `Date.now()` at record-press
    /// time.
    pub fn new(title: impl Into<String>, started_at_ms: f64) -> Self {
        let now = crate::EpochMs::saturating_from_f64(started_at_ms).as_millis();
        Self {
            id: Uuid::new_v4().to_string(),
            title: title.into(),
            started_at_ms,
            ended_at_ms: None,
            status: MeetingStatus::Live,
            calendar_event_id: None,
            audio_path: None,
            language: None,
            speakers: vec![
                Speaker {
                    id: "me".into(),
                    label: "Me".into(),
                    person_id: None,
                    color: None,
                },
                Speaker {
                    id: "them".into(),
                    label: "Them".into(),
                    person_id: None,
                    color: None,
                },
            ],
            summary: None,
            thread_id: None,
            skip_observations: false,
            created_at: now,
            updated_at: now,
        }
    }
}

/// SSE payload from `GET /api/meetings/stream`. Idempotent in the same
/// sense as `CalendarSyncEvent` — replaying the stream produces the same
/// state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MeetingEvent {
    /// A fresh stream can follow a disconnected interval with missed updates.
    StreamOpened,
    Started {
        meeting_id: String,
        started_at_ms: f64,
    },
    Segment {
        meeting_id: String,
        segment: TranscriptSegment,
    },
    /// One chunk was removed from the transcript. Later capture replays of
    /// `segment_id` are ignored, including partial updates of the same id.
    SegmentRemoved {
        meeting_id: String,
        segment_id: String,
    },
    SpeakerLabelChanged {
        meeting_id: String,
        speaker: Speaker,
    },
    Summary {
        meeting_id: String,
        summary: MeetingSummary,
    },
    Ended {
        meeting_id: String,
        ended_at_ms: f64,
        status: MeetingStatus,
    },
    CaptureError {
        meeting_id: String,
        message: String,
    },
    CaptureWarning {
        meeting_id: String,
        message: String,
    },
    TranscriptionCompleted {
        meeting_id: String,
    },
    SpeakersAssigned {
        meeting_id: String,
    },
    /// Emitted by the server after cross-meeting centroid matching completes.
    /// The web reducer refetches the meeting to pick up updated speaker labels.
    SpeakersLinked {
        meeting_id: String,
    },
    PersonObservationsAppended {
        meeting_id: String,
    },
    /// Bulk invalidation or recovery after missed events.
    PeopleUpdated,
    /// A narrow invalidation avoids downloading the address book for one edit.
    PersonChanged {
        person_id: String,
        updated_at: i64,
    },
    /// Resolve the source to its current live target before changing a local cache.
    PersonMerged {
        source_id: String,
    },
    /// The contact was deleted. Drop it from local caches; its observations,
    /// aliases and reminders went with it, and its links were unlinked.
    PersonDeleted {
        person_id: String,
    },
    /// Emitted by the activity monitor when sustained microphone activity
    /// is detected for at least `START_ACTIVITY_SECS` continuously. Fired
    /// BEFORE any meeting is created — carries no meeting_id.
    AudioActivityDetected {
        /// Unix epoch milliseconds at which the sustained activity window
        /// started (i.e. when consecutive_active_secs first reached the
        /// threshold). Used by the web to build a synthetic CalendarEvent id.
        started_at_ms: f64,
    },
    /// Emitted every ~250ms by the capture recorders while a recording is
    /// active. Provides real-time RMS levels so the UI can display a live
    /// audio-level meter without polling.
    AudioLevel {
        meeting_id: String,
        /// Root-mean-square of the microphone audio samples in [0, 1].
        mic_rms: f32,
        /// Root-mean-square of the system audio samples in [0, 1].
        /// `None` when system audio capture is inactive.
        sys_rms: Option<f32>,
    },
}

#[cfg(test)]
mod tests;
