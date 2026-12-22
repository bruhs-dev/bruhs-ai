use super::*;
use std::time::Duration;

pub(super) const WATCH: &str = "linked-follow";

impl Page {
    fn following_history(&self) -> bool {
        if self.history.is_none() || !matches!(self.level, Level::History) || self.draft.fresh {
            return false;
        }
        match self.projects[self.project].threads[self.thread] {
            Thread::Scheduled { .. } => cfg!(target_os = "macos"),
            Thread::Project(_) => self.draft.allowed() && self.controls.active(),
        }
    }

    pub(in super::super) fn pause_following(&mut self, cx: &mut Context<Action>) {
        self.controls.watcher = Arc::new(());
        cx.cancel(WATCH);
    }

    pub(in super::super) fn follow_history(&self, cx: &mut Context<Action>) {
        if self.following_history() {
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
            || !self.following_history()
        {
            return;
        }
        if self.controls.screen != Screen::Chat
            || self.controls.busy()
            || self.draft.reviewing()
            || self.draft.sending()
        {
            self.follow_history(cx);
            return;
        }
        let source = self.sources[self.source].clone();
        if let Some(result) = result {
            let result = if source.current(host.as_ref()) {
                result
            } else {
                Err(CHANGED.into())
            };
            let title = self.project_open().then(|| {
                self.projects[self.project].threads[self.thread]
                    .title()
                    .to_owned()
            });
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
            } else if let Some(previous) = title {
                let name = self.projects[self.project].threads[self.thread].title();
                if previous != name {
                    let mut rows = self.rows.items().to_vec();
                    rows[self.thread].label = bruhs_models::secrets::review_text(name).into();
                    self.rows = shared_rows(rows);
                }
            }
            self.follow_history(cx);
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
