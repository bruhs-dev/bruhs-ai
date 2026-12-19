//! Fixed batching window and one writer: continuous input must not starve saves.

#[derive(Default)]
pub(super) enum SaveQueue {
    #[default]
    Idle,
    Scheduled,
    Writing {
        dirty: bool,
    },
}

impl SaveQueue {
    /// True only for the first edit, which owns the non-resetting batching timer.
    pub(super) fn request(&mut self) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Scheduled;
                true
            }
            Self::Scheduled => false,
            Self::Writing { dirty } => {
                *dirty = true;
                false
            }
        }
    }

    pub(super) fn begin_write(&mut self) {
        *self = Self::Writing { dirty: false };
    }

    /// Dirty state needs another batch after success, or explicit retry on failure.
    pub(super) fn finish(&mut self) -> bool {
        let dirty = matches!(self, Self::Writing { dirty: true });
        *self = Self::Idle;
        dirty
    }
}

#[cfg(test)]
mod tests;
