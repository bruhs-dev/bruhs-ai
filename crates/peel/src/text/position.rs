use super::{TextBuffer, TextSnapshot};
use std::{cell::Cell, rc::Rc};

/// A reading location shared by successive loads of one read-only document.
/// Clones share the location. The position retains no file contents.
#[derive(Clone, Default)]
pub struct ReadingPosition(Rc<Cell<Option<Location>>>);

#[derive(Clone, Copy)]
struct Location {
    line: usize,
    column: usize,
    horizontal: f64,
    offset: f64,
}

impl ReadingPosition {
    /// Create fresh storage for the same document. AppKit records the reading
    /// location on unmount and restores it when this buffer is first shown.
    pub fn buffer(&self) -> TextBuffer {
        let buffer = TextBuffer::default();
        buffer.0.borrow_mut().position = Some(self.clone());
        buffer
    }

    /// Record the first visible UTF-16 offset and the position of its line
    /// relative to the viewport. Invalid offsets clear a previous location.
    pub fn record(&self, text: &TextSnapshot, at: usize, horizontal: f64, offset: f64) {
        self.0.set(None);
        if at >= text.utf16_len() || !horizontal.is_finite() || !offset.is_finite() {
            return;
        }
        let mut column = at;
        for (line, value) in text.slice(0).split_inclusive('\n').enumerate() {
            let count = value.encode_utf16().count();
            if column < count {
                self.0.set(Some(Location {
                    line,
                    column,
                    horizontal,
                    offset,
                }));
                break;
            }
            column -= count;
        }
    }

    /// Resolve to a UTF-16 character boundary, horizontal scroll and vertical
    /// line offset. Shorter documents clamp to their last available line.
    pub fn resolve(&self, text: &TextSnapshot) -> Option<(usize, f64, f64)> {
        let location = self.0.get()?;
        let body = text.slice(0);
        let mut lines = body.split_inclusive('\n');
        let mut value = lines.next()?;
        let mut at = 0;
        for next in lines.take(location.line) {
            at += value.encode_utf16().count();
            value = next;
        }
        let mut column = 0;
        let mut chars = value.chars().peekable();
        while let Some(ch) = chars.next() {
            let end = column + ch.len_utf16();
            if chars.peek().is_none() || end > location.column || matches!(ch, '\n' | '\r') {
                break;
            }
            column = end;
        }
        Some((at + column, location.horizontal, location.offset))
    }
}

impl TextSnapshot {
    /// The document's shared reading location, when enabled on its buffer.
    pub fn reading_position(&self) -> Option<ReadingPosition> {
        self.data.borrow().position.clone()
    }
}

#[cfg(test)]
mod tests;
