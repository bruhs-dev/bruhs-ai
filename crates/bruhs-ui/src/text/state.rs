//! A text view's source, its parsed document and its selection.

use std::rc::Rc;

use super::document::{parse_html, parse_markdown, Document};

/// What the source text is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFormat {
    Markdown,
    Html,
}

/// A position in a document: a segment and a byte offset in its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPosition {
    pub segment: usize,
    pub offset: usize,
}

/// The source and parsed form of one text view, kept across frames.
pub struct TextViewState {
    format: TextFormat,
    source: String,
    document: Rc<Document>,
    /// Where a selection was started and where it now ends.
    pub(super) selection: Option<(TextPosition, TextPosition)>,
    #[cfg(feature = "gpui")]
    pub(super) selecting: bool,
}

impl TextViewState {
    pub fn new(format: TextFormat, source: &str) -> Self {
        Self {
            format,
            source: source.to_string(),
            document: Rc::new(parse(format, source)),
            selection: None,
            #[cfg(feature = "gpui")]
            selecting: false,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn document(&self) -> &Rc<Document> {
        &self.document
    }

    /// Parse a changed source and preserve selection across unchanged content.
    pub fn replace(&mut self, source: &str) -> bool {
        if source == self.source {
            return false;
        }
        let previous = std::mem::replace(&mut self.document, Rc::new(parse(self.format, source)));
        self.source = source.to_string();
        // A selection survives an append only if the text it covers is
        // unchanged: appended Markdown can still rewrite earlier text (a
        // closing `**`, a reference definition).
        if let Some((start, end)) = self.selected_range() {
            let same = (start.segment..=end.segment).all(|segment| {
                let old = previous.segments.get(segment);
                let new = self.document.segments.get(segment);
                match (old, new) {
                    (Some(old), Some(new)) if segment == end.segment => {
                        old.get(..end.offset).is_some()
                            && old.get(..end.offset) == new.get(..end.offset)
                    }
                    (Some(old), Some(new)) => old == new,
                    _ => false,
                }
            });
            if !same {
                self.selection = None;
            }
        }
        self.clamp_selection();
        true
    }

    /// Set a directed selection, rejecting out-of-bounds and split UTF-8 positions.
    pub fn select(&mut self, anchor: TextPosition, head: TextPosition) -> bool {
        self.selection = Some((anchor, head));
        self.clamp_selection();
        self.selection.is_some()
    }

    fn clamp_selection(&mut self) {
        let segments = &self.document.segments;
        let valid = |pos: &TextPosition| {
            segments
                .get(pos.segment)
                .is_some_and(|text| pos.offset <= text.len() && text.is_char_boundary(pos.offset))
        };
        if let Some((anchor, head)) = &self.selection {
            if !valid(anchor) || !valid(head) {
                self.selection = None;
            }
        }
    }

    /// The selection, start first, when it covers any text.
    pub fn selected_range(&self) -> Option<(TextPosition, TextPosition)> {
        let (anchor, head) = self.selection?;
        let (start, end) = if anchor <= head {
            (anchor, head)
        } else {
            (head, anchor)
        };
        (start != end).then_some((start, end))
    }

    /// The selected text; blocks are separated by newlines.
    pub fn selected_text(&self) -> String {
        let Some((start, end)) = self.selected_range() else {
            return String::new();
        };
        let segments = &self.document.segments;
        let mut out = String::new();
        for segment in start.segment..=end.segment {
            let Some(text) = segments.get(segment) else {
                break;
            };
            let from = if segment == start.segment {
                start.offset
            } else {
                0
            };
            let to = if segment == end.segment {
                end.offset
            } else {
                text.len()
            };
            if segment != start.segment {
                out.push('\n');
            }
            // Drawn padding is not text.
            let pads = self
                .document
                .pads
                .get(segment)
                .map_or(&[][..], Vec::as_slice);
            let mut at = from;
            for pad in pads.iter().filter(|pad| pad.end > from && pad.start < to) {
                out.push_str(text.get(at..pad.start.max(at)).unwrap_or_default());
                at = pad.end.min(to);
            }
            out.push_str(text.get(at..to).unwrap_or_default());
        }
        out
    }

    /// Whether `other` parsed to the same document.
    #[cfg(any(test, feature = "test-support"))]
    pub fn parsed_content_eq(&self, other: &Self) -> bool {
        self.document == other.document
    }
}

fn parse(format: TextFormat, source: &str) -> Document {
    match format {
        TextFormat::Markdown => parse_markdown(source),
        TextFormat::Html => parse_html(source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(source: &str) -> TextViewState {
        TextViewState::new(TextFormat::Markdown, source)
    }

    #[test]
    fn selected_text_spans_segments_with_newlines() {
        let mut state = state("first para\n\nsecond para");
        state.selection = Some((
            TextPosition {
                segment: 0,
                offset: 6,
            },
            TextPosition {
                segment: 1,
                offset: 6,
            },
        ));
        assert_eq!(state.selected_text(), "para\nsecond");
    }

    #[test]
    fn a_code_chip_copies_without_its_padding() {
        let mut state = state("run `cargo` now");
        let len = state.document.segments[0].len();
        state.selection = Some((
            TextPosition {
                segment: 0,
                offset: 0,
            },
            TextPosition {
                segment: 0,
                offset: len,
            },
        ));
        assert_eq!(state.selected_text(), "run cargo now");
    }

    #[test]
    fn appending_keeps_the_selection_and_replacing_drops_it() {
        let mut state = state("one");
        let sel = (
            TextPosition {
                segment: 0,
                offset: 0,
            },
            TextPosition {
                segment: 0,
                offset: 3,
            },
        );
        state.selection = Some(sel);
        state.replace("one two");
        assert_eq!(state.selection, Some(sel));
        state.replace("different");
        assert_eq!(state.selection, None);
    }

    #[test]
    fn a_streamed_document_matches_a_fresh_parse() {
        let text = "- a\n- b\n\n```rust\nfn x() {}\n```\n\n[l][r]\n\n[r]: /x\n";
        let mut streamed = state("");
        for (ix, _) in text.char_indices() {
            streamed.replace(&text[..ix]);
        }
        streamed.replace(text);
        assert_eq!(*streamed.document, *state(text).document);
    }
}
