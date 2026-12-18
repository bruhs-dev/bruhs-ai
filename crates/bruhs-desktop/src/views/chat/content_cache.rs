//! Render-ready assistant content, kept between frames.
//!
//! Cache block boundaries separately from background SVG preparation. Prose
//! and stable block IDs remain available while cold renderers work.

use super::assistant_content::parse_content_with_math;
use super::svg_cache::SvgKind;
use super::ParsedAssistantBlock;
use bruhs_models::logic::rich_response::ResponseBlock;
use gpui::{Image, ImageFormat, SharedString};
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

/// An SVG rendered to an image once, or the error that replaced it.
#[derive(Clone)]
pub(super) enum PreparedSvg {
    Pending,
    Image(Arc<Image>),
    Error(SharedString),
}

impl PreparedSvg {
    pub(super) fn from_svg(svg: String) -> Self {
        Self::Image(Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            svg.into_bytes(),
        )))
    }
}

/// One block of an assistant message, ready to turn into elements.
#[derive(Clone)]
pub(super) enum PreparedBlock {
    Markdown(SharedString),
    Math {
        display: bool,
        source: SharedString,
    },
    Mermaid {
        source: SharedString,
    },
    Rich {
        block: Rc<ResponseBlock>,
        identity: SharedString,
    },
}

impl PreparedBlock {
    fn svg_source(&self) -> Option<(SvgKind, SharedString)> {
        match self {
            Self::Math { display, source } => {
                Some((SvgKind::Math { display: *display }, source.clone()))
            }
            Self::Mermaid { source } => Some((SvgKind::Mermaid, source.clone())),
            Self::Markdown(_) | Self::Rich { .. } => None,
        }
    }
}

fn prepare(block: ParsedAssistantBlock) -> Option<PreparedBlock> {
    Some(match block {
        ParsedAssistantBlock::Markdown(markdown) => {
            if markdown.trim().is_empty() {
                return None;
            }
            PreparedBlock::Markdown(markdown.into())
        }
        ParsedAssistantBlock::Math { source, display } => PreparedBlock::Math {
            display,
            source: source.into(),
        },
        ParsedAssistantBlock::Mermaid(source) => PreparedBlock::Mermaid {
            source: source.into(),
        },
        ParsedAssistantBlock::Rich(block) => PreparedBlock::Rich {
            identity: format!("{block:?}").into(),
            block: Rc::new(block),
        },
    })
}

/// A message's blocks with their position among all of its blocks (empty
/// prose blocks are skipped but keep their index, so element ids are the
/// same as when every block was rendered).
pub(super) type PreparedBlocks = Rc<[(usize, PreparedBlock)]>;

/// What a message's prepared blocks were built from.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ContentKey {
    len: usize,
    hash: u64,
    streaming: bool,
}

impl ContentKey {
    fn of(content: &str, streaming: bool) -> Self {
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        Self {
            len: content.len(),
            hash: hasher.finish(),
            streaming,
        }
    }
}

/// Prepared blocks per message index.
#[derive(Default)]
pub(super) struct ContentBlockCache {
    math_disabled: bool,
    entries: RefCell<HashMap<usize, (ContentKey, PreparedBlocks)>>,
    pub(super) svg: super::svg_cache::SvgCache,
    #[cfg(test)]
    pub(super) builds: std::cell::Cell<usize>,
}

impl ContentBlockCache {
    pub(super) fn set_render_math(&mut self, enabled: bool) -> bool {
        if self.math_disabled != enabled {
            return false;
        }
        self.math_disabled = !enabled;
        self.clear();
        true
    }

    /// The blocks of message `index` with text `content`, built only when
    /// they are not cached for exactly this text and streaming state.
    pub(super) fn blocks(&self, index: usize, content: &str, streaming: bool) -> PreparedBlocks {
        let key = ContentKey::of(content, streaming);
        if let Some((cached, blocks)) = self.entries.borrow().get(&index) {
            if *cached == key {
                return Rc::clone(blocks);
            }
        }
        #[cfg(test)]
        self.builds.set(self.builds.get() + 1);
        let blocks: PreparedBlocks =
            parse_content_with_math(content, streaming, !self.math_disabled)
                .into_iter()
                .enumerate()
                .filter_map(|(index, block)| prepare(block).map(|block| (index, block)))
                .collect();
        let previous = self
            .entries
            .borrow_mut()
            .insert(index, (key, Rc::clone(&blocks)));
        if previous.is_some_and(|(_, previous)| {
            let mut old = previous
                .iter()
                .filter_map(|(_, block)| block.svg_source())
                .peekable();
            if old.peek().is_none() {
                return false;
            }
            let current: HashSet<_> = blocks
                .iter()
                .filter_map(|(_, block)| block.svg_source())
                .collect();
            old.any(|source| !current.contains(&source))
        }) {
            self.prune_unused_svg();
        }
        blocks
    }

    /// Forget messages past `len` (the transcript shrank).
    pub(super) fn truncate(&self, len: usize) {
        let removed = {
            let mut entries = self.entries.borrow_mut();
            let before = entries.len();
            entries.retain(|index, _| *index < len);
            entries.len() != before
        };
        if removed {
            self.prune_unused_svg();
        }
    }

    fn prune_unused_svg(&self) {
        let sources: HashSet<_> = self
            .entries
            .borrow()
            .values()
            .flat_map(|(_, blocks)| blocks.iter().filter_map(|(_, block)| block.svg_source()))
            .collect();
        self.svg
            .retain_sources(|kind, source| sources.contains(&(kind, source.clone())));
    }

    pub(super) fn clear(&self) {
        self.entries.borrow_mut().clear();
        self.svg.clear();
    }
}

/// A map that keeps at most `capacity` entries, evicting the least recently
/// used. Small capacities only: lookups touch the recency queue linearly.
pub(super) struct BoundedCache<K, V> {
    capacity: usize,
    map: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K: Clone + Eq + Hash, V: Clone> BoundedCache<K, V> {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(super) fn get(&mut self, key: &K) -> Option<V> {
        let value = self.map.get(key)?.clone();
        self.touch(key);
        Some(value)
    }

    pub(super) fn insert(&mut self, key: K, value: V) {
        if self.map.insert(key.clone(), value).is_some() {
            self.touch(&key);
            return;
        }
        self.order.push_back(key);
        while self.map.len() > self.capacity {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&oldest);
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.map.len()
    }

    fn touch(&mut self, key: &K) {
        if let Some(position) = self.order.iter().position(|queued| queued == key) {
            if let Some(key) = self.order.remove(position) {
                self.order.push_back(key);
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod streaming_tests;
