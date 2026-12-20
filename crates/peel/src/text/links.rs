use super::{Storage, TextBuffer, TextSnapshot, TextStyle};
use std::{ops::Range, sync::Arc};

/// A destination annotated by the text producer. The application decides
/// whether to expose an action and how to validate and open the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLink {
    pub utf16: Range<usize>,
    pub target: Arc<str>,
}

impl TextLink {
    fn shifted(&self, by: usize) -> Self {
        Self {
            utf16: self.utf16.start + by..self.utf16.end + by,
            target: self.target.clone(),
        }
    }
}

impl Storage {
    pub(super) fn copy_links(&mut self, source: &Self, start: usize, end: usize, by: usize) {
        let first = source.links.partition_point(|a| a.utf16.start < start);
        self.links.extend(
            source.links[first..]
                .iter()
                .take_while(|link| link.utf16.end <= end)
                .map(|link| link.shifted(by)),
        );
    }
}

impl TextBuffer {
    /// Append a styled link span. Adjacent spans sharing the same target
    /// allocation form a single link even when their styles differ.
    pub fn push_link(&mut self, text: &str, style: TextStyle, target: &Arc<str>) {
        if text.is_empty() {
            return;
        }
        let start = self.snapshot().utf16_len();
        self.push_styled(text, style);
        let mut data = self.0.borrow_mut();
        let end = data.utf16;
        data.links.push(TextLink {
            utf16: start..end,
            target: target.clone(),
        });
    }
}

impl TextSnapshot {
    /// Visible links in document order, without flattening a streaming tail.
    pub fn links(&self) -> Vec<TextLink> {
        let data = self.data.borrow();
        let mut links: Vec<TextLink> = Vec::new();
        let mut collect = |storage: &Storage, offset: usize| {
            for link in &storage.links {
                if offset + link.utf16.end > self.units {
                    break;
                }
                if let Some(last) = links.last_mut() {
                    if last.utf16.end == offset + link.utf16.start
                        && Arc::ptr_eq(&last.target, &link.target)
                    {
                        last.utf16.end = offset + link.utf16.end;
                        continue;
                    }
                }
                links.push(link.shifted(offset));
            }
        };
        collect(&data, 0);
        if let Some(tail) = &data.pending {
            collect(&tail.data.borrow(), data.utf16);
        }
        links
    }
}
