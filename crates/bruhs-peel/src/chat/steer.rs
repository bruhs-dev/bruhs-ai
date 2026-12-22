use super::{
    composer::Command, Action, Attachments, Context, Conversation, FileStore, Sidebar, Thread,
};
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        attachments::{UploadedFile, SEND_WAITS},
        context_chip::{expand_prompt, ContextChip},
        follow_up::{provider_can_steer, FollowUp, STEER_UNAVAILABLE},
    },
};

#[derive(Default)]
pub(super) struct Pending {
    pub error: Option<String>,
    sent: Option<Sent>,
}

struct Sent {
    inserted: Option<std::sync::Arc<crate::snapshot::StoredMessage>>,
    draft: String,
    chips: Vec<ContextChip>,
    files: Vec<UploadedFile>,
}

pub(super) const STEER_BUSY: &str =
    "Still sending a steer from another thread. Try again in a moment.";

pub(super) fn follow_up(wants_steer: bool, thread: &Thread) -> FollowUp {
    FollowUp {
        wants_steer,
        can_steer: provider_can_steer(AgentProvider::for_model(&thread.model.id)),
    }
}

impl Conversation {
    pub(super) fn steer(
        &mut self,
        thread: &mut Thread,
        (store, pasted): (Option<&FileStore>, &std::collections::HashSet<String>),
        cx: &mut Context<Action>,
    ) -> bool {
        if thread.files.blocked() {
            self.steer.error = Some(SEND_WAITS.into());
            return false;
        }
        let Some(running) = self.running.clone() else {
            return false;
        };
        if self.steer.sent.is_some() {
            return false;
        }
        let prompt = expand_prompt(&thread.draft, &thread.chips)
            .trim()
            .to_owned();
        let (visible, files) = thread.files.take(&prompt);
        let restore = |thread: &mut Thread, files: &[UploadedFile]| {
            thread.files = Attachments::uploaded(files, store);
        };
        if visible.trim().is_empty() {
            restore(thread, &files);
            return false;
        }
        let delivery = running
            .borrow_mut()
            .steer(super::composer::turn_prompt(&visible, &files, pasted));
        let key = thread.key;
        let Some(delivery) = delivery else {
            restore(thread, &files);
            self.steer.error = Some(STEER_UNAVAILABLE.into());
            return false;
        };
        if !cx.submit("steer", move || {
            Action::Composer(Command::Steered(key, delivery()))
        }) {
            restore(thread, &files);
            self.steer.error = Some(STEER_BUSY.into());
            return false;
        }
        let inserted = thread.reply.steer(visible, files.clone());
        self.steer.sent = Some(Sent {
            inserted,
            draft: std::mem::take(&mut thread.draft),
            chips: std::mem::take(&mut thread.chips),
            files,
        });
        true
    }

    pub(super) fn steer_error(&self) -> Option<&str> {
        self.steer.error.as_deref()
    }
}

impl Sidebar {
    pub(super) fn steered(&mut self, key: u64, outcome: Result<(), String>) {
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(state) = live.conversations.get_mut(&key) else {
            return;
        };
        let sent = state.steer.sent.take();
        let Err(error) = outcome else {
            for file in sent.iter().flat_map(|sent| &sent.files) {
                live.pasted_text.remove(&file.path);
            }
            return;
        };
        state.steer.error = Some(error);
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        let Some(sent) = sent else { return };
        if let Some(message) = sent.inserted {
            thread.reply.unsteer(&message);
        }
        if thread.draft.trim().is_empty() && thread.files.is_empty() {
            thread.draft = sent.draft;
            thread.chips = sent.chips;
            thread.files = Attachments::uploaded(&sent.files, live.store.as_ref());
        }
    }
}
