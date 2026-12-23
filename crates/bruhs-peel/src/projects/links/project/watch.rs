use super::*;
use std::time::Duration;

pub(super) const WATCH: &str = "linked-follow";

impl Page {
    pub(in super::super) fn follow_project(&self, cx: &mut Context<Action>) {
        if self.project_target().is_some() && self.controls.active() && !self.draft.fresh {
            cx.after(
                WATCH,
                Duration::from_secs(5),
                event(Edit::Poll(Arc::downgrade(&self.controls.watcher))),
            );
        } else {
            cx.cancel(WATCH)
        }
    }

    pub(super) fn poll(
        &mut self,
        token: Weak<()>,
        host: Arc<dyn Host>,
        result: Option<Result<Arc<Content>, String>>,
        cx: &mut Context<Action>,
    ) {
        if !token.ptr_eq(&Arc::downgrade(&self.controls.watcher))
            || self.pending.is_some()
            || self.project_target().is_none()
        {
            return;
        }
        if self.controls.screen != Screen::Chat
            || self.controls.busy()
            || self.draft.reviewing()
            || self.draft.sending()
        {
            self.follow_project(cx);
            return;
        }
        let source = self.sources[self.source].clone();
        if let Some(result) = result {
            let result = if source.current(host.as_ref()) {
                result
            } else {
                Err(CHANGED.into())
            };
            self.refreshing = true;
            if let Err(message) = result
                .and_then(|v| Arc::try_unwrap(v).map_err(|_| CHANGED.into()))
                .and_then(|c| self.respond(c))
            {
                self.leave_history();
                if !self.draft.dirty() {
                    self.projects.clear();
                    self.level = Level::Hosts;
                }
                self.error = Some(message);
                self.rebuild(cx);
            }
            self.follow_project(cx);
        } else {
            let request = self.request(None);
            cx.latest(WATCH, move || {
                let result = if token.upgrade().is_some() && source.current(host.as_ref()) {
                    host.read_link(source.id, request)
                } else {
                    Err(CHANGED.into())
                };
                event(Edit::Polled(token, result.map(Arc::new)))
            })
        }
    }
}
