//! Text editing without any UI: a string, a selection, motions and undo.
//!
//! Offsets are UTF-8 byte offsets that always sit on char boundaries.

use std::ops::Range;
use std::time::{Duration, Instant};

/// A UTF-8 replacement and the source selection to restore after applying it.
pub struct TextEdit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

impl TextEdit {
    /// Check that applying this edit to the current text yields the committed
    /// value and a valid selection. Avoid copying either full string.
    pub fn transforms(&self, source: &str, next: &str) -> bool {
        source.get(self.range.clone()).is_some()
            && next.get(self.selection.clone()).is_some()
            && next
                .strip_prefix(&source[..self.range.start])
                .and_then(|tail| tail.strip_prefix(&self.text))
                == Some(&source[self.range.end..])
    }

    pub fn insert(range: Range<usize>, text: String, caret: usize) -> Self {
        Self {
            range,
            text,
            selection: caret..caret,
        }
    }
}

/// Visual treatment of a source range. Editing, copy and undo use the original text.
#[derive(Clone, PartialEq, Eq)]
pub enum Display {
    Text,
    Hidden,
    /// Show delimiter text while the selection intersects the enclosing range.
    Delimiter(Range<usize>),
    /// Replace one ASCII source character with one symbol.
    Symbol(char),
}

/// An ordered, non-overlapping UTF-8 source range in an editable field.
#[derive(Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: crate::TextStyle,
    pub display: Display,
}

/// Indent a paragraph at a UTF-8 line start, in logical points from the text edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Indent {
    pub start: usize,
    /// UTF-8 start of the paragraph body. Keep the marker with its first word.
    pub body: usize,
    pub first_line: f64,
    pub continuation: f64,
}

/// A menu for an editable block. A short body can share a row with its menu.
/// The source remains editable and offsets are UTF-8 bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Header {
    pub start: usize,
    pub body: Range<usize>,
    pub label: String,
    pub accessible: String,
    pub background: crate::Rgb,
    /// Style of the menu label.
    pub text: crate::TextStyle,
}

pub type HeaderAction<A> = fn(Option<usize>, Range<usize>) -> A;

/// Presentation of an editable source string. Both lists are in source order.
#[derive(Default)]
pub struct Layout {
    pub spans: Vec<Span>,
    pub indents: Vec<Indent>,
    pub headers: Vec<Header>,
}

/// Paint spans derived from the current source. The host caches these across
/// selection changes and unrelated view updates.
#[derive(Clone, Copy)]
pub struct Presentation {
    pub render: fn(&str, &crate::ControlStyle, crate::TextStyle) -> Layout,
    pub accent: crate::TextStyle,
}

impl PartialEq for Presentation {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.render, other.render) && self.accent == other.accent
    }
}

/// Structural commands offered to a multiline editor before platform defaults.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Enter,
    ShiftEnter,
    Tab,
    ShiftTab,
    /// Unmodified primary click on a glyph, at its first UTF-8 byte.
    /// Returning no edit leaves selection and dragging to the host.
    Click(usize),
}

pub type CommandHandler = fn(&str, Range<usize>, Command) -> Option<TextEdit>;

/// Validate both ends of an application-provided edit before calling native text services.
pub fn resolve_command(
    handler: CommandHandler,
    source: &str,
    selection: Range<usize>,
    command: Command,
) -> Option<(TextEdit, String)> {
    source.get(selection.clone())?;
    if let Command::Click(at) = command {
        source.get(at..)?.chars().next()?;
    }
    let change = handler(source, selection, command)?;
    source.get(change.range.clone())?;
    let mut next = source.to_owned();
    next.replace_range(change.range.clone(), &change.text);
    next.get(change.selection.clone())?;
    Some((change, next))
}

const TYPING_UNDO_INTERVAL: Duration = Duration::from_millis(1000);
const HISTORY_LIMIT: usize = 200;

/// A selection: `anchor` stays put while `head` (the caret) moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn reversed(&self) -> bool {
        self.head < self.anchor
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    text: String,
    selection: Selection,
}

/// The text being edited and its history.
#[derive(Clone, Debug, Default)]
pub struct EditCore {
    pub text: String,
    pub selection: Selection,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(Instant, EditKind)>,
    last_typed_space: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    /// Typing a character: consecutive ones undo together.
    Type,
    /// Anything else undoes on its own.
    Other,
}

impl EditCore {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            ..Self::default()
        }
    }

    /// Replace everything, forgetting history (the caller's `set_value`).
    pub fn reset(&mut self, text: &str, selection: Selection) {
        self.text = text.to_string();
        self.selection = self.clamp(selection);
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
    }

    pub fn clamp_offset(&self, offset: usize) -> usize {
        self.text.floor_char_boundary(offset)
    }

    pub fn clamp(&self, selection: Selection) -> Selection {
        Selection {
            anchor: self.clamp_offset(selection.anchor),
            head: self.clamp_offset(selection.head),
        }
    }

    pub fn set_selection(&mut self, selection: Selection) {
        self.selection = self.clamp(selection);
        self.last_edit = None;
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.range()]
    }

    fn clamp_range(&self, range: Range<usize>) -> Range<usize> {
        let start = self.clamp_offset(range.start);
        let end = self.clamp_offset(range.end);
        start.min(end)..start.max(end)
    }

    /// Replace `range` with `new`, leaving the caret after it. Returns the
    /// range the new text now covers, or `None` when nothing changed.
    pub fn replace(
        &mut self,
        range: Range<usize>,
        new: &str,
        kind: EditKind,
    ) -> Option<Range<usize>> {
        let range = self.clamp_range(range);
        if self.text[range.clone()] == *new {
            return None;
        }
        let now = Instant::now();
        let space = new.contains(char::is_whitespace);
        let coalesce = kind == EditKind::Type
            && self.last_edit.is_some_and(|(at, last)| {
                last == EditKind::Type && now.duration_since(at) < TYPING_UNDO_INTERVAL
            })
            && !space
            && !self.last_typed_space;
        self.last_typed_space = kind == EditKind::Type && space;
        if !coalesce {
            self.undo.push(Snapshot {
                text: self.text.clone(),
                selection: self.selection,
            });
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        let inserted = self.splice(range, new);
        self.last_edit = Some((now, kind));
        Some(inserted)
    }

    /// [`Self::replace`] without an undo step: an IME composition updating
    /// text it already took a step for.
    pub fn replace_in_place(&mut self, range: Range<usize>, new: &str) -> Range<usize> {
        let range = self.clamp_range(range);
        let inserted = self.splice(range, new);
        self.last_edit = None;
        inserted
    }

    fn splice(&mut self, range: Range<usize>, new: &str) -> Range<usize> {
        let start = range.start;
        let end = start + new.len();
        self.text.replace_range(range, new);
        self.selection = Selection::caret(end);
        start..end
    }

    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.redo.push(Snapshot {
            text: std::mem::replace(&mut self.text, snapshot.text),
            selection: std::mem::replace(&mut self.selection, snapshot.selection),
        });
        self.last_edit = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo.pop() else {
            return false;
        };
        self.undo.push(Snapshot {
            text: std::mem::replace(&mut self.text, snapshot.text),
            selection: std::mem::replace(&mut self.selection, snapshot.selection),
        });
        self.last_edit = None;
        true
    }

    pub fn prev_char(&self, offset: usize) -> usize {
        self.text[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(ix, _)| ix)
    }

    pub fn next_char(&self, offset: usize) -> usize {
        self.text[offset..]
            .chars()
            .next()
            .map_or(offset, |c| offset + c.len_utf8())
    }

    /// The start of the word before `offset` (skipping spaces first).
    pub fn prev_word(&self, offset: usize) -> usize {
        let before = &self.text[..offset];
        let mut chars = before.char_indices().rev().peekable();
        while chars.peek().is_some_and(|(_, c)| !is_word(*c)) {
            chars.next();
        }
        let mut start = chars.peek().map_or(0, |(ix, _)| *ix);
        for (ix, c) in chars {
            if !is_word(c) {
                break;
            }
            start = ix;
        }
        start
    }

    /// The end of the word after `offset` (skipping spaces first).
    pub fn next_word(&self, offset: usize) -> usize {
        let after = &self.text[offset..];
        let mut end = offset;
        let mut seen_word = false;
        for (ix, c) in after.char_indices() {
            if is_word(c) {
                seen_word = true;
            } else if seen_word {
                return offset + ix;
            }
            end = offset + ix + c.len_utf8();
        }
        end
    }

    /// The word around `offset`, or the run of other characters there.
    pub fn word_range(&self, offset: usize) -> Range<usize> {
        let class = |c: char| (is_word(c), c.is_whitespace());
        let at = self.text[offset..]
            .chars()
            .next()
            .or_else(|| self.text[..offset].chars().next_back());
        let Some(at) = at else {
            return offset..offset;
        };
        let target = class(at);
        let start = self.text[..offset]
            .char_indices()
            .rev()
            .take_while(|(_, c)| class(*c) == target)
            .last()
            .map_or(offset, |(ix, _)| ix);
        let end = self.text[offset..]
            .char_indices()
            .find(|(_, c)| class(*c) != target)
            .map_or(self.text.len(), |(ix, _)| offset + ix);
        start..end
    }

    /// The start of the logical line holding `offset`.
    pub fn line_start(&self, offset: usize) -> usize {
        self.text[..offset].rfind('\n').map_or(0, |ix| ix + 1)
    }

    /// The end of the logical line holding `offset` (before its newline).
    pub fn line_end(&self, offset: usize) -> usize {
        self.text[offset..]
            .find('\n')
            .map_or(self.text.len(), |ix| offset + ix)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Byte offsets to UTF-16 offsets and back, for the platform's text input.
pub fn to_utf16(text: &str, offset: usize) -> usize {
    let offset = text.floor_char_boundary(offset);
    text[..offset].encode_utf16().count()
}

pub fn from_utf16(text: &str, offset16: usize) -> usize {
    let mut units = 0;
    for (ix, c) in text.char_indices() {
        if units >= offset16 {
            return ix;
        }
        units += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_coalesces_and_undo_redo_restore() {
        let mut core = EditCore::new("");
        for c in ["h", "e", "y"] {
            let at = core.selection.range();
            let _ = core.replace(at, c, EditKind::Type);
        }
        let at = core.selection.range();
        let _ = core.replace(at, " ", EditKind::Type);
        let at = core.selection.range();
        let _ = core.replace(at, "x", EditKind::Type);
        assert_eq!(core.text, "hey x");
        assert!(core.undo());
        assert_eq!(core.text, "hey ");
        assert!(core.undo());
        assert_eq!(core.text, "hey");
        assert!(core.undo());
        assert_eq!(core.text, "");
        assert!(core.redo());
        assert_eq!(core.text, "hey");
    }

    #[test]
    fn words_and_lines() {
        let core = EditCore::new("one two_x  three\nfour");
        assert_eq!(core.prev_word(8), 4);
        assert_eq!(core.next_word(3), 9);
        assert_eq!(core.word_range(5), 4..9);
        assert_eq!(core.line_start(18), 17);
        assert_eq!(core.line_end(2), 16);
    }

    #[test]
    fn offsets_stay_on_char_boundaries() {
        let mut core = EditCore::new("héllo");
        assert_eq!(core.clamp_offset(2), 1);
        assert_eq!(core.next_char(1), 3);
        assert_eq!(core.prev_char(3), 1);
        core.set_selection(Selection::caret(99));
        assert_eq!(core.selection.head, core.text.len());
        assert_eq!(to_utf16("a😀b", 5), 3);
        assert_eq!(from_utf16("a😀b", 3), 5);
    }
}

#[cfg(all(feature = "native", target_os = "macos"))]
pub(crate) mod measure;
