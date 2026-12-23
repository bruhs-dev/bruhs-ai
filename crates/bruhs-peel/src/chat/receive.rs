use super::*;

impl Sidebar {
    pub(crate) fn receive(
        &mut self,
        key: u64,
        generation: u64,
        event: Event,
        cx: &mut Context<Action>,
    ) {
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(state) = live.conversations.get_mut(&key) else {
            return;
        };
        if state.generation != generation || state.running.is_none() {
            return;
        }
        let thread = self.threads.get_mut(&id).expect("running thread");
        let mut changed = None;
        let review = matches!(
            event,
            Event::Permission(_)
                | Event::PermissionCancelled(_)
                | Event::Secret(_)
                | Event::SecretResolved(_)
        );
        let mut attention = None;
        match event {
            Event::Permission(request) => {
                attention = state.attention(&request);
                state.request(key, request, cx);
            }
            Event::PermissionCancelled(id) => state.withdraw(key, &id, cx),
            Event::Session(session) => state.record_session(session),
            Event::Done | Event::Failed(_) | Event::Blocked(_) => {
                state.running.take();
                state.clear_reviews(key, cx);
                state.held = matches!(event, Event::Blocked(_)) && !state.queue.is_empty();
                let error = if let Event::Failed(message) | Event::Blocked(message) = event {
                    Some(message)
                } else {
                    None
                };
                let reason = if error.is_some() {
                    crate::alerts::Reason::Failed
                } else {
                    crate::alerts::Reason::Completed
                };
                let ended = match &error {
                    Some(message) => crate::messaging::Ended::Failed(message.clone()),
                    None => crate::messaging::Ended::Replied(thread.reply.last_answer()),
                };
                thread.reply.finish(false, error);
                thread.updated_at_ms = EpochMs::now().as_millis();
                if id != self.current {
                    self.unread.insert(id.clone());
                }
                live.drain_unless_limited(&id, thread, cx);
                live.stop_clock_when_idle(cx);
                self.settle_thread_waits(key, generation, ended);
                self.refresh_shelves();
                self.thread_attention(&id, reason, cx);
                if id == self.current && reason == crate::alerts::Reason::Completed {
                    self.request_prediction(cx);
                    self.review_completed_turn(cx);
                }
                return;
            }
            Event::Threads(call) => {
                listen(key, state, cx);
                return self.answer_thread_call(key, call, cx);
            }
            Event::Secret(request) => attention = Some(state.secret_request(request)),
            Event::SecretResolved(id) => state.secret_resolved(&id),
            Event::Limited(reset) => state.limited(reset),
            other => changed = thread.reply.apply(other),
        }
        listen(key, state, cx);
        if let Some(message) = changed {
            self.refresh_diff(key, message, cx);
        }
        if review {
            self.refresh_shelves();
        }
        if let Some(reason) = attention {
            self.thread_attention(&id, reason, cx);
        }
    }
}
