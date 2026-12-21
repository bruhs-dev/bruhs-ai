use super::{
    meeting_transport,
    server_client::{self, ServerClient},
};
use bruhs_models::{
    logic::meeting_actions::{validate_meeting, Action, Checkpoint},
    LocalFocusObservation, Meeting, MeetingStatus, SummaryGenerationRequest,
    SummaryGenerationState,
};
use bruhs_peel::meeting_actions::{self, Failure};

pub(super) struct Host(pub(super) tokio::runtime::Handle);

const CHANGED: &str = "This recording has changed. Reload Meetings before trying again.";
const FAILED: &str =
    "Couldn’t verify the owner service’s response. Check your local connection and try again.";

fn owner() -> Result<ServerClient, &'static str> {
    ServerClient::workbench_client()
        .local_owner_client()
        .map_err(|_| FAILED)
}

impl meeting_actions::Host for Host {
    fn delete_recording(&self, meeting: &Meeting) -> Result<(), &'static str> {
        self.0.block_on(remove(&owner()?, meeting))
    }
    fn local_focus(&self, meeting: &Meeting) -> Result<Vec<LocalFocusObservation>, &'static str> {
        let client = owner()?;
        self.0.block_on(async {
            verified(&client, meeting, false).await?;
            client
                .list_local_focus(&meeting.id)
                .await
                .map_err(|_| FAILED)
        })
    }
    fn chat(&self, meeting: &Meeting) -> Result<Meeting, &'static str> {
        self.0.block_on(chat(&owner()?, meeting))
    }
    fn pending(&self, meeting: &Meeting) -> Result<Option<SummaryGenerationRequest>, &'static str> {
        let client = owner()?;
        self.0.block_on(pending(&client, meeting))
    }
    fn perform(
        &self,
        meeting: &Meeting,
        action: Action,
        checkpoint: &Checkpoint,
        model: Option<String>,
    ) -> Result<Meeting, Failure> {
        self.0.block_on(perform(
            &owner().map_err(failure)?,
            meeting,
            action,
            checkpoint,
            model,
        ))
    }
}

async fn verified(
    client: &ServerClient,
    before: &Meeting,
    exact: bool,
) -> Result<Meeting, &'static str> {
    if before.id.trim() != before.id
        || bruhs_models::ids::validate_id(&before.id).is_err()
        || before.audio_path.is_some()
        || validate_meeting(before).is_err()
    {
        return Err(CHANGED);
    }
    let mut current = client
        .get_meeting(&before.id)
        .await
        .map_err(|_| FAILED)?
        .ok_or(CHANGED)?;
    current.audio_path = None;
    if validate_meeting(&current).is_err()
        || current.id != before.id
        || current.started_at_ms != before.started_at_ms
        || current.created_at != before.created_at
        || current.updated_at < before.updated_at
        || current.status == MeetingStatus::Live
        || (exact && &current != before)
    {
        return Err(CHANGED);
    }
    Ok(current)
}

async fn remove(client: &ServerClient, meeting: &Meeting) -> Result<(), &'static str> {
    use bruhs_core::meetings::MeetingDeletion;
    const REFUSED: &str =
        "The server could not confirm deletion. Refresh the meeting before trying again.";
    let mut url = client.local_owner_base().map_err(|_| FAILED)?;
    verified(client, meeting, true).await?;
    url.path_segments_mut()
        .map_err(|_| FAILED)?
        .pop_if_empty()
        .extend(["api", "meetings", &meeting.id, "matching"]);
    let response = client
        .local_owner_http()
        .await
        .map_err(|_| FAILED)?
        .delete(url)
        .json(&MeetingDeletion {
            started_at_ms: meeting.started_at_ms,
            created_at: meeting.created_at,
            updated_at: meeting.updated_at,
        })
        .send()
        .await
        .map_err(|_| REFUSED)?;
    if response.status() != reqwest::StatusCode::NO_CONTENT
        || response
            .headers()
            .get(MeetingDeletion::CONFIRMED)
            .is_none_or(|marker| marker != "1")
    {
        return Err(REFUSED);
    }
    Ok(())
}

async fn chat(client: &ServerClient, before: &Meeting) -> Result<Meeting, &'static str> {
    let current = verified(client, before, false).await?;
    let mut expected = before.clone();
    expected.updated_at = current.updated_at;
    expected.thread_id.clone_from(&current.thread_id);
    if expected != current {
        return Err(CHANGED);
    }
    let thread = client
        .create_or_get_meeting_chat(&before.id)
        .await
        .map_err(|_| FAILED)?;
    if thread.meeting_id.as_ref().map(|id| id.as_str()) != Some(before.id.as_str()) {
        return Err(FAILED);
    }
    let saved = verified(client, &current, false).await?;
    if saved.thread_id.as_deref() != Some(thread.id.as_str()) {
        return Err(FAILED);
    }
    Ok(saved)
}
async fn pending(
    client: &ServerClient,
    meeting: &Meeting,
) -> Result<Option<SummaryGenerationRequest>, &'static str> {
    verified(client, meeting, false).await?;
    let Some(receipt) = client
        .pending_summary_generation(&meeting.id)
        .await
        .map_err(|_| FAILED)?
    else {
        return Ok(None);
    };
    if receipt.request.meeting_id != meeting.id
        || !receipt.request.valid()
        || !matches!(receipt.state, SummaryGenerationState::Pending)
    {
        return Err(FAILED);
    }
    Ok(Some(receipt.request))
}

fn failure(message: &'static str) -> Failure {
    Failure {
        message,
        expected: None,
    }
}

async fn perform(
    client: &ServerClient,
    meeting: &Meeting,
    action: Action,
    checkpoint: &Checkpoint,
    model: Option<String>,
) -> Result<Meeting, Failure> {
    if (action != Action::CancelGeneration
        && bruhs_models::Uuid::parse_str(&checkpoint.token).is_err())
        || bruhs_models::ids::validate_id(&checkpoint.token).is_err()
        || checkpoint.generation.as_ref().is_some_and(|r| {
            r.meeting_id != meeting.id
                || r.request_id != checkpoint.token
                || !r.valid()
                || r.replace_observations && !r.extract_observations
        })
    {
        return Err(failure(CHANGED));
    }
    let exact = matches!(action, Action::Generate { .. } | Action::SetSkip(_));
    if exact && (checkpoint.minimum_version != meeting.updated_at || checkpoint.expected.is_some())
    {
        return Err(failure(CHANGED));
    }
    match action {
        Action::Generate { extract, replace } => {
            if !checkpoint.generation.as_ref().is_some_and(|r| {
                r.extract_observations == extract && r.replace_observations == replace
            }) || extract && meeting.skip_observations
                || replace && meeting.summary.is_none()
            {
                return Err(failure(CHANGED));
            }
        }
        Action::SetSkip(skip)
            if checkpoint.generation.is_some() || skip == meeting.skip_observations =>
        {
            return Err(failure(CHANGED))
        }
        Action::CancelGeneration if checkpoint.generation.is_none() => {
            return Err(failure(CHANGED))
        }
        _ => {}
    }
    let before = verified(client, meeting, exact).await.map_err(failure)?;
    if matches!(action, Action::Generate { .. }) {
        server_client::set_summary_model(model);
    }
    let mut saved = meeting_transport::perform(client, &meeting.id, action, checkpoint.clone())
        .await
        .map_err(|e| Failure {
            message: e.message,
            expected: e.expected,
        })?;
    saved.audio_path = None;
    if saved.created_at != before.created_at
        || saved.started_at_ms != before.started_at_ms
        || saved.updated_at < before.updated_at
        || saved.status == MeetingStatus::Live
    {
        return Err(failure(CHANGED));
    }
    Ok(saved)
}
#[cfg(test)]
#[path = "meetings/tests.rs"]
mod tests;
