use super::{paired::Failure, *};
use std::{
    sync::Weak,
    time::{Duration, Instant},
};

pub(super) type Read = Arc<dyn Fn(Weak<()>) -> Result<Vec<MobileThread>, Failure> + Send + Sync>;

#[derive(Default)]
pub(super) struct Keys {
    ids: HashMap<String, u64>,
    positions: HashMap<u64, usize>,
    next: u64,
}

impl std::ops::Index<&String> for Keys {
    type Output = u64;
    fn index(&self, id: &String) -> &u64 {
        &self.ids[id]
    }
}

impl Keys {
    pub(super) fn updated(&self, threads: &[MobileThread]) -> Result<Self, String> {
        let mut keys = Self {
            ids: HashMap::with_capacity(threads.len()),
            positions: HashMap::with_capacity(threads.len()),
            next: self.next,
        };
        for (index, thread) in threads.iter().enumerate() {
            let key = self
                .ids
                .get(&thread.id)
                .copied()
                .unwrap_or_else(|| keys.allocate());
            if keys.ids.insert(thread.id.clone(), key).is_some() {
                return Err(thread.id.clone());
            }
            keys.positions.insert(key, index);
        }
        Ok(keys)
    }

    fn allocate(&mut self) -> u64 {
        let key = self.next;
        self.next += 1;
        key
    }

    pub(super) fn include(
        &mut self,
        threads: &mut Vec<MobileThread>,
        thread: &MobileThread,
    ) -> u64 {
        if let Some(&key) = self.ids.get(&thread.id) {
            return key;
        }
        let key = self.allocate();
        self.ids.insert(thread.id.clone(), key);
        self.positions.insert(key, threads.len());
        threads.push(thread.clone());
        key
    }

    pub(super) fn position(&self, key: u64) -> Option<usize> {
        self.positions.get(&key).copied()
    }
}

#[derive(Default)]
pub(super) struct Poll {
    pub(super) read: Option<Read>,
    pub(super) offline: bool,
    pending: Option<Arc<()>>,
    due: Option<Instant>,
}

#[derive(Clone)]
pub struct Update {
    owner: Weak<()>,
    result: Option<Result<Arc<Vec<MobileThread>>, Failure>>,
}

const SLOT: &str = "directory-refresh";
const INTERVAL: Duration = Duration::from_secs(8);

impl Inbox {
    pub(super) fn sync_catalog(&mut self, immediate: bool, cx: &mut Context<Action>) {
        let Some(read) = &self.catalog.read else {
            return;
        };
        if !self.foreground
            || self.opened.is_some()
            || self.opening.is_some()
            || self.pages.tab != pages::Tab::Threads
            || self.choosing_project
            || self.commands.busy()
            || self.outbox.as_ref().is_some_and(|queue| queue.open)
            || self.reconnecting.is_some()
        {
            if self.catalog.pending.take().is_some() {
                cx.cancel(SLOT);
            }
            return;
        }
        if self.catalog.pending.is_some() {
            return;
        }
        let now = Instant::now();
        let due = *self.catalog.due.get_or_insert(now + INTERVAL);
        let owner = Arc::downgrade(self.catalog.pending.insert(Arc::new(())));
        if immediate || now >= due {
            let read = read.clone();
            cx.latest(SLOT, move || {
                let result = read(owner.clone()).map(Arc::new);
                Action::Catalog(Update {
                    owner,
                    result: Some(result),
                })
            });
        } else {
            cx.after(
                SLOT,
                due - now,
                Action::Catalog(Update {
                    owner,
                    result: None,
                }),
            );
        }
    }

    pub(super) fn catalog_update(&mut self, event: Update, cx: &mut Context<Action>) {
        if !self
            .catalog
            .pending
            .as_ref()
            .is_some_and(|owner| event.owner.ptr_eq(&Arc::downgrade(owner)))
        {
            return;
        }
        self.catalog.pending = None;
        self.catalog.due = None;
        let Some(result) = event.result else {
            self.sync_catalog(true, cx);
            return;
        };
        match result {
            Ok(threads) => {
                self.catalog.offline = false;
                self.read_offline = false;
                if let Some(queue) = self
                    .outbox
                    .as_mut()
                    .filter(|queue| queue.needs_foreground_read())
                {
                    queue.set_offline(false);
                }
                if self.threads != *threads {
                    let Ok(keys) = self.keys.updated(&threads) else {
                        cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
                        return;
                    };
                    self.keys = keys;
                    self.threads = Arc::unwrap_or_clone(threads);
                    self.refresh();
                    cx.keep_selection("results");
                    cx.keep_selection("working");
                }
            }
            Err(Failure::Unavailable) => {
                self.catalog.offline = true;
                self.catalog.due = Some(Instant::now() + Duration::from_secs(30));
            }
            Err(reason) => cx.emit(Action::Connection(paired::Event::Failed(reason))),
        }
    }
}
