use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Phase {
    Queued(Action),
    Running,
    Recovery,
    AwaitingSave,
    Complete,
    /// Read-only server check; never persisted as saved uncertainty.
    Reading,
}

pub(in crate::views::meetings_hub) struct Entry {
    pub(super) checkpoint: Checkpoint,
    pub(super) phase: Phase,
    pub(super) message: String,
    /// Discovered server-side request that this device never saved.
    pub(super) foreign: Option<bruhs_models::SummaryGenerationRequest>,
}

pub struct MeetingActionStatus {
    pub busy: bool,
    pub recovery: bool,
    /// A saved generation request exists and can be fenced explicitly.
    pub cancellable: bool,
    /// An unresolved request from another client was discovered on the server.
    pub foreign_pending: bool,
    pub message: String,
}

#[derive(Clone)]
pub struct ActionSaveReceipt {
    pub(super) id: String,
    pub(super) token: String,
    pub(super) phase: Phase,
}

impl MeetingsHub {
    pub fn action_checkpoints(&self) -> ActionCheckpoints {
        ActionCheckpoints(
            self.meeting_actions
                .iter()
                .filter(|(_, entry)| {
                    !matches!(
                        entry.phase,
                        Phase::Complete | Phase::AwaitingSave | Phase::Reading
                    )
                })
                .map(|(id, entry)| (id.clone(), entry.checkpoint.clone()))
                .collect(),
        )
    }

    pub fn restore_action_checkpoints(&mut self, saved: ActionCheckpoints) {
        self.meeting_actions = saved.0.into_iter().map(|(id, checkpoint)| (id, Entry {
            checkpoint,
            phase: Phase::Recovery,
            message: "A previous meeting request may have finished. Load the latest saved meeting; generation will not restart automatically.".into(),
            foreign: None,
        })).collect();
    }

    pub fn action_save_receipts(&self) -> Vec<ActionSaveReceipt> {
        self.meeting_actions
            .iter()
            .filter(|(_, entry)| matches!(entry.phase, Phase::Queued(_) | Phase::AwaitingSave))
            .map(|(id, entry)| ActionSaveReceipt {
                id: id.clone(),
                token: entry.checkpoint.token.clone(),
                phase: entry.phase,
            })
            .collect()
    }

    pub fn meeting_action_status(&self, id: &str) -> Option<MeetingActionStatus> {
        self.meeting_actions
            .get(id)
            .map(|entry| MeetingActionStatus {
                busy: matches!(
                    entry.phase,
                    Phase::Queued(_) | Phase::Running | Phase::AwaitingSave | Phase::Reading
                ),
                recovery: entry.phase == Phase::Recovery,
                cancellable: entry.phase == Phase::Recovery
                    && entry.checkpoint.generation.is_some(),
                foreign_pending: entry.phase != Phase::Reading && entry.foreign.is_some(),
                message: entry.message.clone(),
            })
    }

    pub fn meeting_action_blocked(&self, id: &str) -> bool {
        self.meeting_actions
            .get(id)
            .is_some_and(|entry| entry.phase != Phase::Complete)
    }

    pub fn meeting_actions_saved(
        &mut self,
        receipts: Vec<ActionSaveReceipt>,
        cx: &mut Context<'_, Self>,
    ) {
        for receipt in receipts {
            let Some(entry) = self.meeting_actions.get_mut(&receipt.id) else {
                continue;
            };
            if entry.checkpoint.token != receipt.token || entry.phase != receipt.phase {
                continue;
            }
            match entry.phase {
                Phase::Queued(action) => self.launch_meeting_action(receipt.id, action, cx),
                Phase::AwaitingSave => {
                    entry.phase = Phase::Complete;
                    entry.message =
                        "Latest meeting saved on this device. Contact updates sync separately."
                            .into();
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub fn meeting_actions_save_failed(
        &mut self,
        receipts: Vec<ActionSaveReceipt>,
        cx: &mut Context<'_, Self>,
    ) {
        for receipt in receipts {
            let Some(entry) = self.meeting_actions.get_mut(&receipt.id) else {
                continue;
            };
            if entry.checkpoint.token != receipt.token || entry.phase != receipt.phase {
                continue;
            }
            entry.message = match entry.phase {
                Phase::Queued(_) => "Request not sent: its local intent could not be saved. Use Retry save before continuing.",
                _ => "The server result is not saved on this device. Use Retry save; do not regenerate it.",
            }.into();
        }
        cx.notify();
    }
}
