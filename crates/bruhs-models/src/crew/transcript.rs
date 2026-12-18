//! One bruh's conversation as every surface shows it, the Stop fallback for
//! older services and the commands a settings edit turns into.

use super::{crew_commands_ready, grant_set, BruhAccess, BruhDraft, BruhLook, BruhState};
use crate::reactive::{
    OutboxItem, OutboxKind, ReactiveAgent, ReactiveChange, ReactiveCommand, ReactiveRun, RunStatus,
    RunTrigger,
};
use crate::thread_link::parse_delivery;
use crate::EpochMs;

/// One line of a bruh's conversation.
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        clippy::large_enum_variant,
        reason = "cards are a minority of lines; boxing would change the shared API"
    )
)]
#[derive(Debug, Clone, PartialEq)]
pub enum TranscriptItem {
    /// The owner's own words.
    Owner {
        run_id: String,
        text: String,
        at: EpochMs,
        /// The bruh has not answered yet.
        pending: bool,
        /// Who sent it when another thread's agent did, as
        /// [`crate::thread_link::DeliveryView::caption`] words it; `text` is then its body.
        caption: Option<String>,
    },
    /// What the bruh said or reported.
    Bruh {
        run_id: String,
        text: String,
        at: EpochMs,
        /// What woke the bruh; `None` for a reply to the owner.
        trigger: Option<&'static str>,
        failed: bool,
    },
    /// A question or approval waiting inline.
    Card { item: OutboxItem },
    /// A run waiting for the owner's review before it starts: Run sends
    /// `ApproveRun`, Dismiss sends `CancelRun`.
    Review {
        run_id: String,
        /// What woke the bruh.
        trigger: &'static str,
        /// What the run was asked to do.
        prompt: String,
        at: EpochMs,
    },
}

impl TranscriptItem {
    fn at(&self) -> EpochMs {
        match self {
            Self::Owner { at, .. } | Self::Bruh { at, .. } | Self::Review { at, .. } => *at,
            Self::Card { item } => item.created_at,
        }
    }

    fn order(&self) -> (u8, &str) {
        match self {
            Self::Owner { run_id, .. } => (0, run_id),
            Self::Bruh { run_id, .. } | Self::Review { run_id, .. } => (1, run_id),
            Self::Card { item } => (2, &item.id),
        }
    }
}

/// What a bruh says for a run that ended without a result or an error.
pub const STOPPED_LINE: &str = "Stopped.";

fn is_owner_line(run: &ReactiveRun) -> bool {
    match &run.trigger {
        Some(RunTrigger::Chat) => true,
        Some(_) => false,
        None => run.merged_runs.is_empty() && run.owner_message.as_deref() == Some(&run.prompt),
    }
}

/// The conversation with one bruh: the owner's messages, what it answered or
/// reported, its open questions and approvals, and the runs waiting for the
/// owner's review, oldest first. A run that ended without a word reads as
/// [`STOPPED_LINE`], or as its reason when it was cancelled with one.
#[must_use]
pub fn transcript(
    agent_id: &str,
    runs: &[ReactiveRun],
    outbox: &[OutboxItem],
) -> Vec<TranscriptItem> {
    conversation_items(agent_id, runs, outbox, false)
}

/// Include the prompt that started each turn in a scheduled thread.
pub fn task_transcript(
    agent_id: &str,
    runs: &[ReactiveRun],
    outbox: &[OutboxItem],
) -> Vec<TranscriptItem> {
    conversation_items(agent_id, runs, outbox, true)
}

fn conversation_items(
    agent_id: &str,
    runs: &[ReactiveRun],
    outbox: &[OutboxItem],
    show_prompts: bool,
) -> Vec<TranscriptItem> {
    let mut items = Vec::new();
    for run in runs.iter().filter(|run| run.agent_id == agent_id) {
        let chat = matches!(run.trigger, Some(RunTrigger::Chat));
        if is_owner_line(run)
            || (show_prompts
                && !matches!(run.status, RunStatus::AwaitingReview | RunStatus::Merged))
        {
            let said = run.owner_message.as_deref().unwrap_or(&run.prompt);
            let (text, caption) = match parse_delivery(said) {
                Some(view) => (view.body.to_string(), Some(view.caption())),
                None => (said.to_string(), None),
            };
            items.push(TranscriptItem::Owner {
                run_id: run.id.clone(),
                text,
                at: run.created_at,
                pending: run.status.is_pending() || run.status == RunStatus::Running,
                caption,
            });
        }
        if run.status == RunStatus::Merged {
            continue;
        }
        let trigger = run.trigger.as_ref().map_or("Event", RunTrigger::label);
        if run.status == RunStatus::AwaitingReview {
            items.push(TranscriptItem::Review {
                run_id: run.id.clone(),
                trigger,
                prompt: run.prompt.clone(),
                at: run.created_at,
            });
            continue;
        }
        let room_reply = run.status == RunStatus::Completed
            && run.trigger.as_ref().and_then(RunTrigger::room_id).is_some()
            && run
                .result
                .as_deref()
                .is_none_or(|text| text.trim().is_empty());
        if room_reply && super::room::asked_only(run, outbox) {
            continue;
        }
        let (text, failed) = match (&run.result, &run.error) {
            // A room run that wrote no reply says what the room shows.
            _ if room_reply => (super::room::room_reply_text(run), false),
            (Some(result), _) => (result.clone(), false),
            (None, Some(error))
                if matches!(run.status, RunStatus::Failed | RunStatus::Interrupted) =>
            {
                (error.clone(), true)
            }
            (None, None) if matches!(run.status, RunStatus::Failed | RunStatus::Interrupted) => {
                (STOPPED_LINE.to_string(), run.status == RunStatus::Failed)
            }
            (None, error) if run.status == RunStatus::Cancelled => (
                error.clone().unwrap_or_else(|| STOPPED_LINE.to_string()),
                false,
            ),
            _ => continue,
        };
        items.push(TranscriptItem::Bruh {
            run_id: run.id.clone(),
            text,
            at: run.updated_at,
            trigger: (!chat).then_some(trigger),
            failed,
        });
    }
    items.extend(
        outbox
            .iter()
            .filter(|item| item.agent_id == agent_id && item.kind == OutboxKind::Ask)
            .map(|item| TranscriptItem::Card { item: item.clone() }),
    );
    items.sort_by(|a, b| a.at().cmp(&b.at()).then_with(|| a.order().cmp(&b.order())));
    items
}

/// What Stop sends: one command to a current service, a cancel per live run
/// to an older one that rejects the newer commands.
#[must_use]
pub fn stop_commands(protocol: u32, runs: &[ReactiveRun]) -> Vec<ReactiveCommand> {
    if crew_commands_ready(protocol) {
        return vec![ReactiveCommand::StopAll];
    }
    runs.iter()
        .filter(|run| run.status.is_pending() || run.status == RunStatus::Running)
        .map(|run| ReactiveCommand::CancelRun { id: run.id.clone() })
        .collect()
}

/// What ⌘. says once every stop command went through.
pub const STOPPED_ALL: &str = "Stopped all bruhs.";

/// Send each stop command in order, going on past a failure, so one
/// rejected cancel never keeps the rest from stopping. Returns each error.
pub async fn send_stop_commands<F, Fut>(commands: Vec<ReactiveCommand>, mut send: F) -> Vec<String>
where
    F: FnMut(ReactiveCommand) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let mut failed = Vec::new();
    for command in commands {
        if let Err(error) = send(command).await {
            failed.push(error);
        }
    }
    failed
}

/// What ⌘. says after its sends: [`STOPPED_ALL`] only when none failed.
pub fn stop_all_result(failed: &[String]) -> Result<&'static str, String> {
    match failed {
        [] => Ok(STOPPED_ALL),
        [only] => Err(format!("Couldn't stop every bruh: {only}")),
        [first, rest @ ..] => Err(format!(
            "Couldn't stop every bruh: {first} ({} more failed)",
            rest.len()
        )),
    }
}

/// A bruh's settings as the editor holds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BruhSettings {
    pub name: String,
    pub instructions: String,
    pub model: String,
    pub effort: Option<String>,
    pub look: BruhLook,
    pub access: BruhAccess,
    pub computer: bool,
    /// The Global vault entries granted to the bruh.
    pub vault: Vec<String>,
}

/// The commands a settings edit needs: the agent first, then the bruh, then
/// its Computer, then its vault grants (compared as sets). A look only edit
/// never touches the agent.
#[must_use]
pub fn settings_commands(
    agent: &ReactiveAgent,
    state: &BruhState,
    edited: &BruhSettings,
) -> Vec<ReactiveCommand> {
    let mut commands = Vec::new();
    if agent.name != edited.name
        || agent.instructions != edited.instructions
        || agent.model != edited.model
    {
        commands.push(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAgent {
                agent: ReactiveAgent {
                    name: edited.name.clone(),
                    instructions: edited.instructions.clone(),
                    model: edited.model.clone(),
                    ..agent.clone()
                },
            },
        });
    }
    if state.look != edited.look || state.access != edited.access || state.effort != edited.effort {
        commands.push(ReactiveCommand::SetBruh {
            agent_id: agent.id.clone(),
            look: edited.look.clone(),
            access: edited.access.clone(),
            effort: edited.effort.clone(),
        });
    }
    if state.computer != edited.computer {
        commands.push(ReactiveCommand::SetComputer {
            agent_id: agent.id.clone(),
            on: edited.computer,
        });
    }
    let grants = grant_set(&edited.vault);
    if grant_set(&state.vault) != grants {
        commands.push(ReactiveCommand::SetVault {
            agent_id: agent.id.clone(),
            entries: grants,
        });
    }
    commands
}

/// The command that makes a new bruh from a draft.
#[must_use]
pub fn create_command(
    id: String,
    draft: &BruhDraft,
    look: BruhLook,
    project_path: Option<String>,
) -> ReactiveCommand {
    ReactiveCommand::CreateBruh {
        agent: ReactiveAgent {
            id,
            name: draft.name.clone(),
            instructions: draft.instructions.clone(),
            memory: String::new(),
            model: draft.model.clone(),
            project_path: project_path.unwrap_or_default(),
            enabled: true,
        },
        look,
        access: BruhAccess::default(),
        effort: draft.effort.clone(),
    }
}

#[cfg(test)]
mod tests;
