use super::FileEntry;
use std::{cmp::Ordering, collections::BinaryHeap, io};

pub(super) struct Selection {
    limit: usize,
    next_order: usize,
    entries: Vec<FileEntry>,
    best: Option<BinaryHeap<Ranked>>,
}

struct Ranked {
    key: (bool, String, usize),
    entry: FileEntry,
}

impl Selection {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            next_order: 0,
            entries: Vec::new(),
            best: None,
        }
    }

    pub(super) fn push(&mut self, entry: FileEntry) -> io::Result<()> {
        if self.limit == 0 {
            return Ok(());
        }
        let order = self.next_order;
        self.next_order = order
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Directory entry order is exhausted."))?;
        if self.best.is_none() && self.entries.len() < self.limit {
            self.entries.push(entry);
            return Ok(());
        }
        let best = self.best.get_or_insert_with(|| {
            std::mem::take(&mut self.entries)
                .into_iter()
                .enumerate()
                .map(|(order, entry)| Ranked {
                    key: (!entry.is_directory, entry.name.to_lowercase(), order),
                    entry,
                })
                .collect()
        });
        let is_file = !entry.is_directory;
        if best.peek().is_some_and(|worst| is_file && !worst.key.0) {
            return Ok(());
        }
        // The read ordinal preserves stable ties, including at the cutoff.
        let candidate = Ranked {
            key: (is_file, entry.name.to_lowercase(), order),
            entry,
        };
        match best.peek_mut() {
            Some(mut worst) if candidate.key < worst.key => *worst = candidate,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Vec<FileEntry> {
        match self.best {
            Some(best) => best
                .into_sorted_vec()
                .into_iter()
                .map(|ranked| ranked.entry)
                .collect(),
            None => {
                sort(&mut self.entries);
                self.entries
            }
        }
    }
}

fn sort(entries: &mut [FileEntry]) {
    // With at most one comparison, cached keys cannot be reused.
    if entries.len() <= 2 {
        entries.sort_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        return;
    }
    entries.sort_by_cached_key(|entry| (!entry.is_directory, entry.name.to_lowercase()));
}

impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for Ranked {}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.cmp(&other.key)
    }
}

#[cfg(test)]
mod tests;
