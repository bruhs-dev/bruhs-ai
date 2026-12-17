use super::{App, Context, Key, Session};
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    task::{Context as PollContext, Wake, Waker},
    time::Instant,
};

type Job = (Key, Option<u64>);

#[derive(Default)]
pub(super) struct Ready {
    pending: VecDeque<Weak<Signal>>,
    posted: bool,
}

struct Signal {
    key: Job,
    ready: AtomicBool,
    queue: Weak<Mutex<Ready>>,
    notify: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        if self.ready.swap(true, Ordering::AcqRel) {
            return;
        }
        let Some(queue) = self.queue.upgrade() else {
            return;
        };
        let post = {
            let mut q = queue.lock().expect("ready queue");
            q.pending.push_back(Arc::downgrade(self));
            !std::mem::replace(&mut q.posted, true)
        };
        if post {
            self.notify.get().expect("already polled")();
        }
    }
}

pub(super) struct Local<A> {
    future: Pin<Box<dyn Future<Output = A>>>,
    signal: Arc<Signal>,
}

impl<A> Drop for Local<A> {
    fn drop(&mut self) {
        self.signal.ready.store(true, Ordering::Release);
    }
}

impl<A> Context<A> {
    /// Run a nonblocking future on the window thread. A replacement drops
    /// the previous future on that thread. Use latest for blocking work.
    pub fn local(&mut self, key: Key, future: impl Future<Output = A> + 'static) {
        self.cancel(key);
        self.schedule((key, None), future);
    }

    /// Independent jobs of the same kind, keyed by stable model identity.
    /// Replacing one job never cancels a sibling or a window-wide read.
    pub fn local_for(&mut self, key: Key, id: u64, future: impl Future<Output = A> + 'static) {
        self.schedule((key, Some(id)), future);
    }

    pub fn cancel_local_for(&mut self, key: Key, id: u64) {
        self.local.remove(&(key, Some(id)));
    }

    fn schedule(&mut self, key: Job, future: impl Future<Output = A> + 'static) {
        let queue = self.ready.get_or_insert_with(Default::default);
        let signal = Arc::new(Signal {
            key,
            ready: AtomicBool::new(true),
            queue: Arc::downgrade(queue),
            notify: OnceLock::new(),
        });
        queue
            .lock()
            .expect("ready queue")
            .pending
            .push_back(Arc::downgrade(&signal));
        self.local.insert(
            key,
            Local {
                future: Box::pin(future),
                signal,
            },
        );
    }

    fn current(&self, signal: &Weak<Signal>) -> bool {
        signal.upgrade().is_some_and(|s| {
            self.local
                .get(&s.key)
                .is_some_and(|job| Arc::ptr_eq(&job.signal, &s))
        })
    }
}

impl<M: App> Session<M> {
    /// Poll each initially ready job once. The notifier must enqueue a later
    /// event on the window thread and may run on any thread.
    pub fn poll_local(&mut self, notify: impl Fn() + Copy + Send + Sync + 'static) {
        self.poll_ready(None, notify);
    }

    /// Like poll_local, but yield between jobs at the supplied deadline.
    /// Even an expired deadline permits one poll for forward progress.
    pub fn poll_local_until(
        &mut self,
        deadline: Instant,
        notify: impl Fn() + Copy + Send + Sync + 'static,
    ) {
        self.poll_ready(Some(deadline), notify);
    }

    #[cfg(feature = "native")]
    pub(crate) fn poll_frame(&mut self, notify: impl Fn() + Copy + Send + Sync + 'static) {
        if self.context.ready.is_some() {
            self.poll_local_until(Instant::now() + std::time::Duration::from_millis(2), notify);
        }
    }

    fn poll_ready(
        &mut self,
        deadline: Option<Instant>,
        notify: impl Fn() + Copy + Send + Sync + 'static,
    ) {
        let Some(queue) = self.context.ready.clone() else {
            return;
        };
        let count = {
            let mut q = queue.lock().expect("ready queue");
            q.posted = true;
            q.pending.len()
        };
        let mut changed = false;
        let mut polled = false;
        for _ in 0..count {
            if polled && deadline.is_some_and(|at| Instant::now() >= at) {
                break;
            }
            let next = queue
                .lock()
                .expect("ready queue")
                .pending
                .pop_front()
                .expect("single reader");
            let Some(signal) = next.upgrade() else {
                continue;
            };
            let Some(job) = self.context.local.get_mut(&signal.key) else {
                continue;
            };
            if !Arc::ptr_eq(&job.signal, &signal) {
                continue;
            }
            signal.notify.get_or_init(|| Box::new(notify));
            signal.ready.swap(false, Ordering::AcqRel);
            polled = true;
            let waker = Waker::from(signal.clone());
            if let std::task::Poll::Ready(action) = job
                .future
                .as_mut()
                .poll(&mut PollContext::from_waker(&waker))
            {
                self.context.local.remove(&signal.key);
                self.context.emit(action);
                self.deliver_actions();
                changed = true;
            }
        }
        if changed {
            self.commit();
        }
        let post = {
            let mut q = queue.lock().expect("ready queue");
            while q.pending.front().is_some_and(|s| !self.context.current(s)) {
                q.pending.pop_front();
            }
            q.posted = !q.pending.is_empty();
            q.posted
        };
        if post {
            notify();
        } else if self.context.local.is_empty() {
            self.context.ready = None;
        }
    }
}
