use super::server_client::ServerClient;
use bruhs_models::Meeting;
use bruhs_peel::{SpeakerChange, SpeakerHost, SpeakerReview};

pub(super) struct Host(pub(super) tokio::runtime::Handle);

const CHANGED: &str = "Recording or contact changed. Reload the meeting before editing.";
const FAILED: &str = "Couldn’t verify the speaker change. Check your owner connection and retry.";

impl SpeakerHost for Host {
    fn change(&self, review: &SpeakerReview) -> Result<Meeting, &'static str> {
        let client = super::automations::owner().map_err(|_| FAILED)?;
        self.0.block_on(apply(&client, review))
    }
}

async fn apply(client: &ServerClient, review: &SpeakerReview) -> Result<Meeting, &'static str> {
    if !review.valid() {
        return Err(CHANGED);
    }
    let mid = &review.before.id;
    let sid = &review.speaker_id;
    let mut current = client
        .get_meeting(mid)
        .await
        .map_err(|_| FAILED)?
        .ok_or(CHANGED)?;
    current.audio_path = None;
    let retry = review.accepts(&current);
    if !retry && current != *review.before {
        return Err(CHANGED);
    }
    let mut segments = client.list_segments(mid).await.map_err(|_| FAILED)?;
    bruhs_models::validate_transcript_records(mid, &segments).map_err(|_| CHANGED)?;
    segments.retain(|segment| !segment.partial);
    segments.sort_by_key(|segment| segment.start_ms);
    if segments.as_slice() != review.segments.as_ref() {
        return Err(CHANGED);
    }
    if let SpeakerChange::Link(target) = &review.change {
        let people = client.list_people().await.map_err(|_| FAILED)?;
        let mut matches = people.iter().filter(|person| person.id == target.id);
        if matches.next() != Some(target.as_ref()) || matches.next().is_some() {
            return Err(CHANGED);
        }
    }
    if retry {
        return Ok(current);
    }
    let mut saved = match &review.change {
        SpeakerChange::Rename(label) => client.update_speaker_label(mid, sid, label.clone()).await,
        SpeakerChange::Link(person) => client.link_speaker_to_person(mid, sid, &person.id).await,
    }
    .map_err(|_| FAILED)?;
    saved.audio_path = None;
    review.accepts(&saved).then_some(saved).ok_or(FAILED)
}

#[cfg(test)]
#[path = "speakers/tests.rs"]
mod tests;
