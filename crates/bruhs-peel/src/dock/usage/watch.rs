use super::*;
use std::time::Duration;

const CLOCK: Key = "usage-reconcile";
const JOURNAL: Key = "usage-journal";

/// Wait for the next coalesced local journal revision. False ends the subscription.
pub type UsageFeed = Box<dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = bool>>>>;

#[derive(Default)]
pub(super) struct Watch {
    running: bool,
    pub(super) dirty: bool,
    feed: Option<UsageFeed>,
}

impl Watch {
    fn next(&self, cx: &mut Context<Action>) {
        if let Some(next) = &self.feed {
            let revision = next();
            cx.local(JOURNAL, async move { edit(Edit::Journal(revision.await)) });
        }
    }

    fn schedule(cx: &mut Context<Action>) {
        cx.after(CLOCK, Duration::from_secs(30), edit(Edit::Reconcile));
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Action>) {
        cx.cancel(CLOCK);
        cx.cancel(JOURNAL);
        *self = Self::default();
    }
}

impl Usage {
    pub(super) fn start_watch(&mut self, cx: &mut Context<Action>) {
        if self.watch.running || self.limits.active {
            return;
        }
        self.watch.running = true;
        self.watch.feed = self.limits.host.as_ref().and_then(|host| host.watch());
        self.watch.next(cx);
        if self.history.load.is_some() || self.watch.feed.is_some() {
            Watch::schedule(cx);
        }
    }

    fn history_visible(&self) -> bool {
        !self.limits.active
            && !self.prices.open
            && !self.sources.open
            && self.filters.is_none()
            && !self.history.nested()
    }

    pub fn update(&mut self, event: Edit, cx: &mut Context<Action>) {
        match event {
            Edit::Reconcile if self.watch.running => {
                Watch::schedule(cx);
                if self.history_visible() && !self.history.pending() {
                    self.load_history(true, cx);
                }
            }
            Edit::Journal(alive) if self.watch.feed.is_some() => {
                if alive {
                    self.watch.dirty = true;
                    self.watch.next(cx);
                } else {
                    self.watch.feed = None;
                }
            }
            other => self.dispatch(other, cx),
        }
        if self.limits.active && self.watch.running {
            self.watch.stop(cx);
        }
        if self.watch.dirty && self.history_visible() && !self.history.local_pending {
            self.load_history(false, cx);
        }
    }
}
