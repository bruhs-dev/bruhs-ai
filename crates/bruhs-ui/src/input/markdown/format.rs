use super::{Mark, MarkdownEdit, Projection};
use std::ops::Range;

/// Result of a rich-composer shortcut in source byte offsets.
pub enum MarkEdit {
    Move(usize),
    Pending,
    Replace(MarkdownEdit),
}

impl Mark {
    /// Decode a primary-modifier chord after excluding other modifiers.
    pub fn shortcut(key: &str, shift: bool) -> Option<Self> {
        match (key, shift) {
            ("b", false) => Some(Self::Bold),
            ("i", false) => Some(Self::Italic),
            ("s", true) => Some(Self::Strike),
            ("e", false) => Some(Self::Code),
            _ => None,
        }
    }

    pub fn toggle(self, pending: &mut Vec<Self>) {
        if let Some(index) = pending.iter().position(|m| *m == self) {
            pending.remove(index);
        } else {
            pending.push(self);
        }
    }
}

impl Projection {
    /// Apply a mark to the selected source or leave it pending for the next insertion.
    /// Supply the exact text used to construct the projection.
    pub fn format_mark(
        &self,
        source: &str,
        selected: Range<usize>,
        mark: Mark,
    ) -> Option<MarkEdit> {
        source.get(selected.clone())?;
        if self.fences.iter().any(|f| f.covers(source, &selected)) {
            return None;
        }
        let existing = self
            .marks
            .iter()
            .filter(|m| {
                m.kind == mark
                    && ((m.inner.start <= selected.start && selected.end <= m.inner.end)
                        || m.outer == selected)
            })
            .min_by_key(|m| m.outer.len());
        if selected.is_empty() {
            return Some(match existing {
                Some(m) if selected.start == m.inner.end => MarkEdit::Move(m.outer.end),
                Some(m) if selected.start == m.inner.start => MarkEdit::Move(m.outer.start),
                _ => MarkEdit::Pending,
            });
        }
        let (replace, text, after) = if let Some(m) = existing {
            let from = selected.start.max(m.inner.start);
            let to = selected.end.min(m.inner.end);
            let delimiter = &source[m.outer.start..m.inner.start];
            let mut result = String::new();
            if from > m.inner.start {
                result.push_str(&source[m.outer.start..from]);
                result.push_str(delimiter);
            }
            let start = m.outer.start + result.len();
            result.push_str(&source[from..to]);
            let end = m.outer.start + result.len();
            if to < m.inner.end {
                result.push_str(delimiter);
                result.push_str(&source[to..m.outer.end]);
            }
            (m.outer.clone(), result, start..end)
        } else {
            let delimiter = mark.delimiter();
            let start = selected.start + delimiter.len();
            let text = format!("{delimiter}{}{delimiter}", &source[selected.clone()]);
            (selected.clone(), text, start..start + selected.len())
        };
        Some(MarkEdit::Replace(MarkdownEdit {
            range: replace,
            text,
            selection: after,
        }))
    }

    /// Wrap the next committed input, respecting the delimiter spelling in this source.
    pub fn format_insertion(
        &self,
        source: &str,
        range: Range<usize>,
        text: &str,
        marks: &[Mark],
    ) -> MarkdownEdit {
        let delimiters: Vec<_> = marks
            .iter()
            .map(|mark| {
                self.marks
                    .iter()
                    .find(|m| m.kind == *mark && m.inner.contains(&range.start))
                    .map_or(mark.delimiter(), |m| &source[m.outer.start..m.inner.start])
            })
            .collect();
        let open = delimiters.concat();
        let close: String = delimiters.into_iter().rev().collect();
        let end = range.start + open.len() + text.len();
        MarkdownEdit::insert(range, format!("{open}{text}{close}"), end)
    }
}
