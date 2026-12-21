use bruhs_models::{Meeting, MeetingStatus, PersonProfile, Speaker, SpeakerId, TranscriptSegment};
use std::{collections::HashSet, sync::Arc};

/// One user-approved correction to a saved transcript.
#[derive(Clone)]
pub enum SpeakerChange {
    Rename(String),
    Link(Arc<PersonProfile>),
}

/// A reviewed recording and the specific speaker being corrected.
pub struct SpeakerReview {
    pub before: Arc<Meeting>,
    pub segments: Arc<[TranscriptSegment]>,
    pub speaker_id: String,
    pub change: SpeakerChange,
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.trim() == id && bruhs_models::ids::validate_id(id).is_ok()
}

pub(crate) fn linkable(id: &str) -> bool {
    matches!(
        SpeakerId::parse(id),
        Some(SpeakerId::Them | SpeakerId::Cluster(_))
    )
}

pub(crate) fn valid_label(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

impl SpeakerReview {
    /// Verify path components, final transcript membership and edit eligibility.
    pub fn valid(&self) -> bool {
        let m = &self.before;
        let sid = &self.speaker_id;
        let mut ids = HashSet::new();
        valid_id(&m.id)
            && m.audio_path.is_none()
            && m.started_at_ms.is_finite()
            && m.status != MeetingStatus::Live
            && valid_id(sid)
            && m.speakers.iter().all(|s| ids.insert(&s.id))
            && bruhs_models::validate_transcript_records(&m.id, &self.segments).is_ok()
            && self
                .segments
                .iter()
                .any(|s| !s.partial && s.speaker_id.as_ref() == Some(sid))
            && match &self.change {
                SpeakerChange::Rename(name) => {
                    valid_label(name)
                        && name.trim() == name
                        && m.speakers.iter().any(|s| s.id == *sid && s.label != *name)
                }
                SpeakerChange::Link(person) => {
                    linkable(sid)
                        && valid_id(&person.id)
                        && valid_label(&person.display_name)
                        && !m.speakers.iter().any(|s| {
                            s.id == *sid
                                && s.person_id.as_ref() == Some(&person.id)
                                && s.label == person.display_name
                        })
                }
            }
    }

    pub(crate) fn corrected(&self) -> Speaker {
        let mut speaker = self
            .before
            .speakers
            .iter()
            .find(|s| s.id == self.speaker_id)
            .cloned()
            .unwrap_or_else(|| Speaker {
                id: self.speaker_id.clone(),
                label: String::new(),
                person_id: None,
                color: None,
            });
        match &self.change {
            SpeakerChange::Rename(name) => speaker.label.clone_from(name),
            SpeakerChange::Link(person) => {
                speaker.label.clone_from(&person.display_name);
                speaker.person_id = Some(person.id.clone());
            }
        }
        speaker
    }

    /// A retry may already have reached the owner. Accept only this exact change.
    pub fn accepts(&self, saved: &Meeting) -> bool {
        if saved.updated_at <= self.before.updated_at {
            return false;
        }
        let mut expected = self.before.as_ref().clone();
        let corrected = self.corrected();
        if let Some(current) = expected
            .speakers
            .iter_mut()
            .find(|s| s.id == self.speaker_id)
        {
            *current = corrected;
        } else {
            expected.speakers.push(corrected);
        }
        expected.updated_at = saved.updated_at;
        &expected == saved
    }
}

/// Owner service on a worker thread. Meeting audio stays private.
pub trait SpeakerHost: Send + Sync {
    /// Verify the reviewed records before sending just the new label or person identifier.
    fn change(&self, review: &SpeakerReview) -> Result<Meeting, &'static str>;
}
