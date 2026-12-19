use super::menu::{Event, COMPACT};
use crate::{chat::Live, Action, Sidebar, Thread};
use bruhs_models::{
    agent::AgentProvider,
    logic::compact::{cache_window_ms, warm_summary_due, IdleSummary, IDLE_POLL},
    num::ToFloatLossy,
};
use peel::Context;

const POLL: peel::Key = "warm-summary";

impl Live {
    fn warm_summary_due(&self, id: &str, thread: &Thread) -> bool {
        if self.working(thread.key)
            || self.places.placing(thread.key)
            || AgentProvider::for_model(&thread.model.id) != AgentProvider::Claude
            || !self.can_send(thread)
        {
            return false;
        }
        if self
            .conversations
            .get(&thread.key)
            .is_some_and(|state| state.held || state.editing() || state.queue.has_for(id))
        {
            return false;
        }
        let Some(reading) = thread.reply.latest_context_reading() else {
            return false;
        };
        let now = self.context.now().as_millis();
        let idle = thread
            .reply
            .last_activity_ms()
            .map_or(0., |then| now.saturating_sub(then).to_f64_lossy());
        warm_summary_due(
            self.context.idle,
            reading.used,
            idle,
            cache_window_ms(self.context.api_key),
        )
    }
}

impl Sidebar {
    pub(crate) fn arm_warm_summary(&self, cx: &mut Context<Action>) {
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.context.idle == IdleSummary::WhileWarm)
        {
            cx.after(POLL, IDLE_POLL, Action::Context(Event::WarmPoll));
        }
    }

    pub(super) fn warm_poll(&mut self, cx: &mut Context<Action>) {
        self.arm_warm_summary(cx);
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        if !live.warm_summary_due(&self.current, thread) {
            return;
        }
        live.launch(&self.current, thread, COMPACT.into(), Vec::new(), cx);
        self.refresh_shelves();
    }
}
