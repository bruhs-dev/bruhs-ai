use super::Mutex;
use std::sync::PoisonError;

/// The one item in flight between an emit and the stream's poll.
pub(super) struct Slot<T>(pub(super) Mutex<Option<T>>);

impl<T> Slot<T> {
    /// Stores `item`, or gives it back if the slot is taken.
    pub(super) fn put(&self, item: T) -> Option<T> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Some(item);
        }
        *slot = Some(item);
        None
    }

    pub(super) fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}
