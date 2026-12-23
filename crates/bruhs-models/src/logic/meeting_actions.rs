use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub summary: Option<crate::MeetingSummary>,
    pub skip: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub token: String,
    pub minimum_version: i64,
    pub expected: Option<Box<Expected>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::SummaryGenerationRequest>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "BTreeMap<String, Checkpoint>")]
pub struct ActionCheckpoints(pub BTreeMap<String, Checkpoint>);

impl TryFrom<BTreeMap<String, Checkpoint>> for ActionCheckpoints {
    type Error = &'static str;
    fn try_from(records: BTreeMap<String, Checkpoint>) -> Result<Self, Self::Error> {
        if records.iter().any(|(id, record)| {
            id.trim().is_empty()
                || id.len() > 128
                || crate::Uuid::parse_str(&record.token).is_err()
                || record.generation.as_ref().is_some_and(|request| {
                    !request.valid()
                        || request.meeting_id != *id
                        || request.request_id != record.token
                        || (request.replace_observations && !request.extract_observations)
                })
        }) {
            return Err("Saved meeting request contains an invalid identity.");
        }
        Ok(Self(records))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Generate { extract: bool, replace: bool },
    SetSkip(bool),
    LoadLatest,
    CancelGeneration,
}

pub fn validate_meeting(meeting: &crate::Meeting) -> Result<(), &'static str> {
    if meeting.id.trim().is_empty()
        || meeting.id.len() > 128
        || !meeting.started_at_ms.is_finite()
        || meeting
            .ended_at_ms
            .is_some_and(|end| !end.is_finite() || end < meeting.started_at_ms)
    {
        return Err("Meeting cache contains an invalid identity or timestamp.");
    }
    Ok(())
}
