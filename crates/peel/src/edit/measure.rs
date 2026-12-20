use crate::Key;
use std::cell::Cell;
use std::hash::{BuildHasher, RandomState};

thread_local! {
    static HASH: RandomState = RandomState::new();
    static ACTIVE: Cell<Option<Anchor>> = const { Cell::new(None) };
}

pub(crate) fn digest(text: &str) -> u64 {
    HASH.with(|state| state.hash_one(text))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Anchor {
    key: Key,
    document: u64,
    source: u64,
    start: usize,
    len: usize,
}

impl Anchor {
    pub(crate) fn new(key: Key, document: u64, text: &str, start: usize, len: usize) -> Self {
        Self {
            key,
            document,
            source: digest(text),
            start,
            len,
        }
    }

    pub(crate) fn selection(key: Key, document: u64, source: u64) -> Option<(usize, usize)> {
        ACTIVE
            .get()
            .filter(|a| (a.key, a.document, a.source) == (key, document, source))
            .map(|a| (a.start, a.len))
    }

    pub(crate) fn enter(current: Option<Self>) -> impl Drop {
        struct Restore(Option<Anchor>);
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.set(self.0);
            }
        }
        Restore(ACTIVE.replace(current))
    }
}
