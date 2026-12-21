use super::{Storage, TextBuffer, TextSnapshot, TextStyle};
use std::ops::Range;

/// A copyable block of literal text. The label and controls are outside
/// the document, so selecting across blocks still selects only the source.
#[derive(Clone, PartialEq, Eq)]
pub struct Snippet {
    pub utf16: Range<usize>,
    pub label: &'static str,
    pub wrap: bool,
    /// The source is incomplete. Copy still uses the exact current range.
    pub partial: bool,
    pub style: TextStyle,
    pub inset: u16,
    pub end_inset: u16,
}

impl Snippet {
    pub const HEADER_HEIGHT: u16 = if cfg!(target_os = "ios") { 44 } else { 30 };

    fn shifted(&self, by: usize, final_before: usize) -> Self {
        Self {
            utf16: self.utf16.start + by..self.utf16.end + by,
            partial: self.partial && self.utf16.start >= final_before,
            ..self.clone()
        }
    }
}

impl Storage {
    fn snippets_in(&self, start: usize, end: usize) -> impl Iterator<Item = &Snippet> {
        let first = self.snippets.partition_point(|s| s.utf16.start < start);
        self.snippets[first..]
            .iter()
            .take_while(move |s| s.utf16.end <= end)
    }

    pub(super) fn copy_snippets(
        &mut self,
        source: &Self,
        start: usize,
        fragment: &TextSnapshot,
        by: usize,
    ) {
        self.snippets.extend(
            source
                .snippets_in(start, fragment.units)
                .map(|s| s.shifted(by, fragment.final_snippets_before)),
        );
    }
}

impl TextBuffer {
    /// Append a block starting on a fresh paragraph. Spans are ordered UTF-8
    /// byte ranges. Invalid or overlapping spans never discard source text.
    pub fn push_snippet(
        &mut self,
        label: &'static str,
        text: &str,
        plain: TextStyle,
        spans: impl IntoIterator<Item = (Range<usize>, TextStyle)>,
    ) {
        self.push_snippet_with_wrap(true, label, text, plain, spans);
    }

    /// Set the initial line wrapping policy on hosts with horizontal snippet scrolling.
    pub fn push_snippet_with_wrap(
        &mut self,
        wrap: bool,
        label: &'static str,
        text: &str,
        plain: TextStyle,
        spans: impl IntoIterator<Item = (Range<usize>, TextStyle)>,
    ) {
        self.push_snippet_with_status(wrap, false, label, text, plain, spans);
    }

    /// Append literal text with an explicit completion state for copy feedback.
    pub fn push_snippet_with_status(
        &mut self,
        wrap: bool,
        partial: bool,
        label: &'static str,
        text: &str,
        plain: TextStyle,
        spans: impl IntoIterator<Item = (Range<usize>, TextStyle)>,
    ) {
        if text.is_empty() {
            return;
        }
        let start = self.snapshot().utf16_len();
        let original = self.0.borrow().paragraph;
        let mut column = original.unwrap_or_default();
        let mut first = cfg!(any(target_os = "macos", target_os = "ios"));
        if first {
            column.header_height = Snippet::HEADER_HEIGHT;
            let mut header = column;
            column.before = 0;
            header.before = header.before.saturating_add(Snippet::HEADER_HEIGHT);
            self.set_paragraph(Some(header));
        }
        let mut push = |part: &str, style| {
            if first {
                if let Some(at) = part.find('\n') {
                    self.push_styled(&part[..=at], style);
                    self.set_paragraph(Some(column));
                    first = false;
                    self.push_styled(&part[at + 1..], style);
                    return;
                }
            }
            self.push_styled(part, style);
        };
        let mut at = 0;
        for (range, style) in spans {
            if range.start < at || range.is_empty() {
                continue;
            }
            let Some(token) = text.get(range.clone()) else {
                continue;
            };
            push(&text[at..range.start], plain);
            push(token, style);
            at = range.end;
        }
        push(&text[at..], plain);
        self.set_paragraph(original);
        let mut data = self.0.borrow_mut();
        let end = data.utf16;
        data.snippets.push(Snippet {
            utf16: start..end,
            label,
            wrap,
            partial,
            style: plain,
            inset: column.inset,
            end_inset: column.end_inset,
        });
    }
}

impl TextSnapshot {
    /// Treat snippets starting before this UTF-16 offset as complete, even
    /// when their source ended early. Earlier snapshots keep their labels.
    #[must_use]
    pub fn with_final_snippets_before(mut self, offset: usize) -> Self {
        self.final_snippets_before = offset.min(self.units);
        self
    }

    /// Visit blocks starting in a UTF-16 interval. Indices count from the
    /// document start even when only a window of its stream is visible.
    pub fn visit_snippets(&self, range: Range<usize>, mut visit: impl FnMut(usize, Snippet)) {
        let data = self.data.borrow();
        let collect = |storage: &Storage,
                       base: usize,
                       offset: usize,
                       end: usize,
                       final_before: usize,
                       visit: &mut dyn FnMut(usize, Snippet)| {
            let first = storage
                .snippets
                .partition_point(|s| s.utf16.start < range.start.saturating_sub(offset));
            for (index, item) in storage.snippets.iter().enumerate().skip(first) {
                if item.utf16.end > end || item.utf16.start + offset >= range.end {
                    break;
                }
                visit(base + index, item.shifted(offset, final_before));
            }
        };
        collect(
            &data,
            0,
            0,
            self.units,
            self.final_snippets_before,
            &mut visit,
        );
        if let Some(pending) = data.pending.as_ref().filter(|_| self.units > data.utf16) {
            let tail = pending.data.borrow();
            let end = pending.units.min(self.units - data.utf16);
            collect(
                &tail,
                data.snippets.len(),
                data.utf16,
                end,
                self.pending_final_before(pending, data.utf16),
                &mut visit,
            );
        }
    }

    fn pending_final_before(&self, pending: &Self, offset: usize) -> usize {
        pending
            .final_snippets_before
            .max(self.final_snippets_before.saturating_sub(offset))
    }

    /// Find a block containing this UTF-16 position, including a block that
    /// starts before the visible viewport or belongs to the streaming tail.
    pub fn snippet_at(&self, at: usize) -> Option<Snippet> {
        if at >= self.units {
            return None;
        }
        let data = self.data.borrow();
        let lookup = |storage: &Storage, offset: usize, end: usize, final_before: usize| {
            let local = at - offset;
            let past = storage.snippets.partition_point(|s| s.utf16.start <= local);
            let block = storage.snippets.get(past.checked_sub(1)?)?;
            (block.utf16.contains(&local) && block.utf16.end <= end)
                .then(|| block.shifted(offset, final_before))
        };
        if at < data.utf16 {
            return lookup(&data, 0, self.units, self.final_snippets_before);
        }
        let pending = data.pending.as_ref()?;
        let storage = pending.data.borrow();
        lookup(
            &storage,
            data.utf16,
            pending.units.min(self.units - data.utf16),
            self.pending_final_before(pending, data.utf16),
        )
    }

    pub fn has_snippets(&self) -> bool {
        let data = self.data.borrow();
        data.snippets
            .first()
            .is_some_and(|s| s.utf16.end <= self.units)
            || data.pending.as_ref().is_some_and(|tail| {
                self.units > data.utf16
                    && tail
                        .data
                        .borrow()
                        .snippets
                        .first()
                        .is_some_and(|s| s.utf16.end <= tail.units.min(self.units - data.utf16))
            })
    }
}

#[cfg(test)]
mod tests;
