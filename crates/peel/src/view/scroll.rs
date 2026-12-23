use super::{Key, Rect, View};

/// A viewport in window coordinates. Descendant frames are relative to the
/// content origin, regardless of the current native scroll position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollArea {
    pub key: Key,
    pub viewport: Rect,
    pub content_width: f64,
    pub content_height: f64,
    pub label: &'static str,
    /// The view to keep in sight when it changes. AppKit scrolls to it once
    /// and then leaves the position to the user.
    pub reveal: Option<Key>,
    /// Show the scroll thumb only while the pointer is over the area.
    pub quiet: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Extent {
    Height(f64),
    Width {
        minimum: f64,
        wrap: usize,
        supported: bool,
    },
}

impl ScrollArea {
    pub(crate) fn horizontal(self) -> bool {
        self.content_width > self.viewport.width
    }

    pub(crate) fn limit(self) -> f64 {
        (self.content_width - self.viewport.width)
            .max(self.content_height - self.viewport.height)
            .max(0.)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Spec {
    pub key: Key,
    pub extent: Extent,
    pub label: &'static str,
    pub reveal: Option<Key>,
    pub quiet: bool,
}

impl Spec {
    pub fn new(key: Key, extent: Extent) -> Self {
        Self {
            key,
            extent,
            label: "",
            reveal: None,
            quiet: false,
        }
    }
}

impl<A> View<A> {
    /// Keep at least this much vertical content inside a shorter viewport.
    /// AppKit, UIKit and headless sessions with scroll areas retain the
    /// viewport by key. Flat backends and nested areas use normal stack
    /// sizing.
    pub fn scroll_y(mut self, key: Key, content_height: u16) -> Self {
        self.scroll = Some(Spec::new(key, Extent::Height(content_height.into())));
        self
    }

    /// Scroll vertically like `scroll_y`, keeping this view's natural
    /// height as the content height.
    pub fn scroll_y_fit(mut self, key: Key) -> Self {
        self.scroll = Some(Spec::new(key, Extent::Height(self.natural_height())));
        self
    }

    /// Name a scroll area for assistive technologies. Has no effect on a
    /// view that does not scroll.
    pub fn scroll_label(mut self, label: &'static str) -> Self {
        if let Some(spec) = &mut self.scroll {
            spec.label = label;
        }
        self
    }

    /// Scroll a vertical area to the control named `key` when the area first
    /// appears and whenever the key changes, by the shortest distance. Only
    /// AppKit follows this request.
    pub fn scroll_reveal(mut self, key: Option<Key>) -> Self {
        if let Some(spec) = &mut self.scroll {
            spec.reveal = key;
        }
        self
    }

    /// Show the AppKit scroll thumb only while the pointer is over the area.
    /// The scroll bar stays available to assistive technologies.
    pub fn quiet_scrollbar(mut self) -> Self {
        if let Some(spec) = &mut self.scroll {
            spec.quiet = true;
        }
        self
    }
}
