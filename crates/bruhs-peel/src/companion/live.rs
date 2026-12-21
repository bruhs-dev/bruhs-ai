use super::{
    paired::{Event, Failure},
    Action, Context, History, Inbox, MobileThreadSnapshot,
};
use bruhs_models::mobile::{MobileThreadState, REFRESH_MS};
use std::{
    cell::RefCell,
    future::poll_fn,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::{Duration, Instant},
};

pub type Watch = Arc<dyn Fn(Arc<MobileThreadSnapshot>) -> Box<dyn Feed> + Send + Sync>;

pub trait Feed {
    fn poll_frame(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Result<MobileThreadSnapshot, Failure>>;
}

#[derive(Default)]
pub(super) struct Live {
    pub(super) watch: Option<Watch>,
    stream: Option<Stream>,
    pub(super) failed_at: Option<Instant>,
}

struct Stream {
    owner: Arc<()>,
    feed: Rc<RefCell<Box<dyn Feed>>>,
}

#[derive(Clone)]
pub struct Frame {
    owner: Arc<()>,
    update: Result<Arc<MobileThreadSnapshot>, Failure>,
}

impl Stream {
    fn listen(&self, cx: &mut Context<Action>) {
        let owner = self.owner.clone();
        let feed = self.feed.clone();
        cx.local("follow", async move {
            let update = poll_fn(|cx| feed.borrow_mut().poll_frame(cx))
                .await
                .map(Arc::new);
            Action::Frame(Frame { owner, update })
        });
    }
}

impl Inbox {
    pub(super) fn stop_follow(&mut self, cx: &mut Context<Action>) {
        cx.cancel("follow");
        self.live.stream = None;
    }

    pub(super) fn retry_follow(&self, cx: &mut Context<Action>) {
        if self.foreground
            && self.terminal.is_none()
            && self.changes.is_none()
            && self.pages.connection.is_some()
            && self
                .opened()
                .is_some_and(|t| self.live.watch.is_some() || t.state == MobileThreadState::Running)
        {
            cx.after("follow", Duration::from_secs(30), Action::Follow);
        }
    }

    pub(super) fn follow(&mut self, cx: &mut Context<Action>) {
        if !self.foreground
            || self.reading
            || self.terminal.is_some()
            || self.changes.is_some()
            || self.pages.connection.is_none()
            || self.live.stream.is_some()
        {
            return;
        }
        if self.outbox.as_ref().is_some_and(|q| q.offline) {
            self.retry_follow(cx);
            return;
        }
        let (Some(thread), Some(History::Ready(page))) = (self.opened(), &self.history) else {
            return;
        };
        let cooldown = self
            .live
            .failed_at
            .and_then(|at| Duration::from_secs(30).checked_sub(at.elapsed()));
        if let (Some(watch), None) = (&self.live.watch, cooldown) {
            let stream = Stream {
                owner: Arc::new(()),
                feed: Rc::new(RefCell::new(watch(page.shared_page()))),
            };
            stream.listen(cx);
            self.live.stream = Some(stream);
        } else if thread.state == MobileThreadState::Running
            || cooldown.is_some()
                && (thread.state != MobileThreadState::Idle || thread.needs_answer)
        {
            cx.after("follow", Duration::from_millis(REFRESH_MS), Action::Follow);
        } else if let Some(delay) = cooldown {
            cx.after("follow", delay, Action::Follow);
        }
    }

    pub(super) fn frame(&mut self, frame: Frame, cx: &mut Context<Action>) {
        let Some(stream) = self
            .live
            .stream
            .as_ref()
            .filter(|s| Arc::ptr_eq(&s.owner, &frame.owner))
        else {
            return;
        };
        match frame.update {
            Ok(snapshot) if self.opened().is_some_and(|t| t.id == snapshot.thread.id) => {
                stream.listen(cx);
                self.apply_snapshot(self.opened.expect("open thread"), snapshot, cx);
            }
            Err(reason @ (Failure::Access | Failure::Storage)) => {
                self.stop_follow(cx);
                cx.emit(Action::Connection(Event::Failed(reason)));
            }
            Ok(_) | Err(Failure::Unavailable) => {
                self.stop_follow(cx);
                self.live.failed_at = Some(Instant::now());
                self.follow(cx);
            }
        }
    }
}
