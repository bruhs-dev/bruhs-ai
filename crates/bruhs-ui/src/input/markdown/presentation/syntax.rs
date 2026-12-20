use crate::input::code_fence::{Fence, MAX_INLINE_HEADERS};
use crate::input::language::language;
use crate::text::CodePanel;
use bruhs_models::syntax::{highlight_code, Token};
use peel::edit::{Display, Span};
use peel::TextStyle;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};

#[cfg(test)]
mod tests;

#[derive(Default)]
struct Blocks {
    hash: RandomState,
    recent: VecDeque<(u64, Box<[Token]>)>,
    count: usize,
}

impl Blocks {
    const MAX_TOKENS: usize = 8192;

    fn scan(&mut self, id: &str, code: &str, paint: impl FnOnce(&[Token])) {
        let key = self.hash.hash_one((id, code));
        if let Some(index) = self.recent.iter().position(|(k, _)| *k == key) {
            let entry = self.recent.remove(index).expect("recent block");
            paint(&entry.1);
            self.recent.push_front(entry);
            return;
        }
        let mut raw = Vec::new();
        highlight_code(id, code, 0, &mut raw);
        paint(&raw);
        if raw.len() > Self::MAX_TOKENS {
            return;
        }
        while self.recent.len() >= MAX_INLINE_HEADERS || self.count + raw.len() > Self::MAX_TOKENS {
            let (_, tokens) = self.recent.pop_back().expect("oldest block");
            self.count -= tokens.len();
        }
        self.count += raw.len();
        self.recent.push_front((key, raw.into_boxed_slice()));
    }
}

thread_local! {
    static BLOCKS: RefCell<Blocks> = RefCell::default();
}

pub(super) fn append(
    spans: &mut Vec<Span>,
    source: &str,
    fences: &[Fence],
    body: TextStyle,
    panel: CodePanel,
) {
    BLOCKS.with_borrow_mut(|blocks| {
        for fence in fences {
            let Some(lang) = language(&source[fence.tag.clone()]) else {
                continue;
            };
            if lang.id.is_empty() || fence.body.is_empty() {
                continue;
            }
            let at = fence.body.start;
            blocks.scan(lang.id, &source[fence.body.clone()], |tokens| {
                spans.extend(tokens.iter().map(|(range, kind)| Span {
                    range: at + range.start..at + range.end,
                    style: TextStyle {
                        foreground: Some(panel.token_color(*kind)),
                        ..body
                    },
                    display: Display::Text,
                }));
            });
        }
    });
}
