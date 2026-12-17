//! Per-thread counters for offscreen tests. A layout request is not a
//! shaping cache miss. Count repeated requests even within a single draw.
use std::cell::Cell;
#[derive(Default, Copy, Clone)]
pub struct Work {
    pub source_bytes: usize,
    pub paragraphs: usize,
    pub layouts: usize,
}
thread_local! {
    static WORK: Cell<Work> = Cell::default();
}

pub fn take() -> Work {
    WORK.take()
}

pub(super) fn parsed(bytes: usize, doc: &super::document::Document) {
    let mut work = take();
    work.source_bytes += bytes;
    work.paragraphs += doc
        .blocks
        .iter()
        .filter(|b| matches!(b, super::document::Block::Paragraph(_)))
        .count();
    WORK.set(work);
}

#[cfg(feature = "gpui")]
pub(super) fn layout() {
    let mut work = take();
    work.layouts += 1;
    WORK.set(work);
}
