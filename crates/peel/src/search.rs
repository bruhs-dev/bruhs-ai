use crate::{ControlStyle, TextSnapshot};
use std::ops::Range;

#[derive(Default)]
pub(crate) struct Selection {
    active: Option<Range<usize>>,
    original: Range<usize>,
    displayed: Range<usize>,
    offsets: Option<Offsets>,
}

impl Selection {
    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn displayed_match(&self) -> Option<Range<usize>> {
        self.active.as_ref().map(|_| self.displayed.clone())
    }

    pub(crate) fn update(
        &mut self,
        text: &TextSnapshot,
        style: Option<&ControlStyle>,
        replaced: bool,
        selection: impl FnOnce() -> Range<usize>,
    ) -> Option<Range<usize>> {
        if replaced {
            self.active = None;
            self.offsets = None;
        }
        let requested = style.and_then(|s| s.search_match.as_ref());
        if requested == self.active.as_ref() {
            return None;
        }
        let current = selection();
        let previous = self.active.take();
        if let Some(range) = requested.filter(|r| !r.is_empty()) {
            let offsets = self.offsets.get_or_insert_with(|| Offsets::new(text));
            if range.end <= offsets.scalars {
                if previous.is_none() || current != self.displayed {
                    self.original = current;
                }
                self.active = Some(range.clone());
                self.displayed = offsets.native(range.start)..offsets.native(range.end);
                return Some(self.displayed.clone());
            }
        }
        (previous.is_some() && current == self.displayed).then(|| self.original.clone())
    }
}

struct Offsets {
    scalars: usize,
    pairs: Vec<usize>,
}

impl Offsets {
    fn new(text: &TextSnapshot) -> Self {
        let body = text.slice(0);
        let mut pairs = Vec::new();
        let scalars = if cfg!(target_os = "linux") {
            body.chars().count()
        } else {
            if text.utf16_len() != body.len() {
                pairs.extend(
                    body.chars()
                        .enumerate()
                        .filter_map(|(i, ch)| (ch.len_utf16() == 2).then_some(i)),
                );
            }
            text.utf16_len() - pairs.len()
        };
        Self { scalars, pairs }
    }

    fn native(&self, scalar: usize) -> usize {
        scalar + self.pairs.partition_point(|&index| index < scalar)
    }
}

#[test]
fn document_search_selection_respects_unicode_edits_and_manual_selection() {
    let mut buffer = crate::TextBuffer::default();
    buffer.push("🍊 café 🍊");
    let text = buffer.snapshot();
    let mut state = Selection::default();
    let style = ControlStyle {
        search_match: Some(2..6),
        ..Default::default()
    };
    let expected = if cfg!(target_os = "linux") {
        2..6
    } else {
        3..7
    };
    assert_eq!(
        state.update(&text, Some(&style), false, || 0..1),
        Some(expected.clone())
    );
    assert_eq!(state.update(&text, Some(&style), false, || panic!()), None);
    assert_eq!(
        state.update(&text, None, false, || expected.clone()),
        Some(0..1)
    );
    state.update(&text, Some(&style), false, || 1..2);
    assert_eq!(state.update(&text, None, false, || 0..0), None);
    state.update(&text, Some(&style), false, || 1..2);
    assert_eq!(state.update(&text, None, true, || panic!()), None);
    let invalid = ControlStyle {
        search_match: Some(5..usize::MAX),
        ..Default::default()
    };
    assert_eq!(state.update(&text, Some(&invalid), false, || 0..0), None);
}
