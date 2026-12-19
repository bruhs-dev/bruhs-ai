use super::{Action, Context, EpochMs, Live, Thread};

type ThreadAnswer = std::sync::Arc<dyn Fn(bruhs_models::thread_link::ThreadReply) + Send + Sync>;

/// One `bruhs_threads` call from a running turn, answered once.
#[derive(Clone)]
pub struct ThreadCall {
    pub(crate) operation: bruhs_models::thread_link::ThreadOperation,
    pub(crate) answer: ThreadAnswer,
}

impl ThreadCall {
    /// `answer` delivers the reply to the waiting tool call.
    pub fn new(
        operation: bruhs_models::thread_link::ThreadOperation,
        answer: impl Fn(bruhs_models::thread_link::ThreadReply) + Send + Sync + 'static,
    ) -> Self {
        Self {
            operation,
            answer: std::sync::Arc::new(answer),
        }
    }
}

impl Live {
    pub(crate) fn queued(&self, key: u64) -> usize {
        self.conversations.get(&key).map_or(0, |c| c.queue.len())
    }

    pub(crate) fn idle(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_none_or(|c| c.running.is_none() && !c.held && c.queue.is_empty())
    }

    pub(crate) fn generation(&self, key: u64) -> u64 {
        self.conversations.get(&key).map_or(0, |c| c.generation)
    }

    pub(crate) fn deliver_or_queue(
        &mut self,
        id: &str,
        thread: &mut Thread,
        prompt: String,
        settings: &super::placement::Settings,
        cx: &mut Context<Action>,
    ) -> bool {
        if self.idle(thread.key) && self.can_send(thread) {
            self.place_and_launch(id, thread, prompt, Vec::new(), settings, cx);
            return self.working(thread.key);
        }
        let state = self.conversations.entry(thread.key).or_default();
        if let Some(queued) = state
            .queue
            .push_with_chips(id, &prompt, &[], EpochMs::now().as_f64())
        {
            self.last_queue_key += 1;
            state.add_row(id, queued, self.last_queue_key);
        }
        false
    }
}
