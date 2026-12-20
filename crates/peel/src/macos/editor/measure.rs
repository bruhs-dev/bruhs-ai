use super::{
    presentation::LayoutDelegate, DefinedClass, Key as EditorKey, NSTextInputClient, ProtocolObject,
};
use crate::{
    edit::{
        measure::{digest, Anchor},
        Layout, Presentation,
    },
    Control, ControlStyle, Input,
};
use std::cell::RefCell;

use super::{style, TextStyle};
use objc2::AnyThread;
use objc2_app_kit::{NSFontAttributeName, NSLayoutManager, NSTextContainer, NSTextStorage};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
struct Key {
    font: crate::Font,
    size: u16,
    width: f64,
    limit: usize,
    digest: u64,
}

thread_local! {
    static LAST: Cell<Option<(Key, usize)>> = const { Cell::new(None) };
}

impl TextStyle {
    pub(crate) fn appkit_lines(self, text: &str, width: f64, limit: usize) -> Option<usize> {
        if !width.is_finite() || width <= 0. {
            return None;
        }
        if text.is_empty() || limit <= 1 {
            return Some(limit.min(1));
        }
        let key = Key {
            font: self.font,
            size: self.size,
            width,
            limit,
            digest: digest(text),
        };
        if let Some((_, lines)) = LAST.get().filter(|(previous, _)| *previous == key) {
            return Some(lines);
        }
        let lines = objc2::rc::autoreleasepool(|_| measure(self, text, width, limit, None))?;
        LAST.set(Some((key, lines)));
        Some(lines)
    }
}

fn measure(
    style: TextStyle,
    text: &str,
    width: f64,
    limit: usize,
    rich: Option<(&Layout, NSRange)>,
) -> Option<usize> {
    let storage = NSTextStorage::new();
    storage.replaceCharactersInRange_withString(NSRange::new(0, 0), &NSString::from_str(text));
    let range = NSRange::new(0, storage.length());
    // SAFETY: The font attribute takes an NSFont and the range spans the storage's UTF-16 text.
    unsafe { storage.addAttribute_value_range(NSFontAttributeName, &style::font(style), range) };
    let manager = NSLayoutManager::new();
    let _delegate = rich.map(|(runs, selection)| {
        let delegate = LayoutDelegate::new();
        delegate
            .ivars()
            .prepare_measurement(&storage, text, runs, style, width, selection);
        manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        delegate
    });
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 0.));
    container.setLineFragmentPadding(0.);
    container.setMaximumNumberOfLines(limit);
    manager.addTextContainer(&container);
    storage.addLayoutManager(&manager);
    let glyphs = manager.glyphRangeForTextContainer(&container);
    let mut headers = rich
        .into_iter()
        .flat_map(|(runs, _)| {
            super::headers::ranges(text, &runs.headers).filter(move |(header, _, _)| {
                super::headers::required_width(text, header, style, runs) > width
            })
        })
        .map(|(_, start, _)| start)
        .peekable();
    let mut at = glyphs.location;
    let mut lines = 0;
    while at < glyphs.location + glyphs.length && lines < limit {
        let mut line = NSRange::new(0, 0);
        // SAFETY: The index belongs to the laid-out range and line is writable for the call.
        unsafe { manager.lineFragmentRectForGlyphAtIndex_effectiveRange(at, &mut line) };
        let next = line.location.checked_add(line.length)?;
        if next <= at {
            return None;
        }
        at = next;
        lines += 1;
        if headers
            .peek()
            .is_some_and(|start| *start <= manager.characterIndexForGlyphAtIndex(next - 1))
        {
            headers.next();
            lines = (lines + 1).min(limit);
        }
    }
    if lines < limit && manager.extraLineFragmentTextContainer().is_some() {
        lines += 1;
    }
    (lines != 0).then_some(lines)
}

impl<M: crate::App> super::super::Host<M> {
    pub(in crate::macos) fn editor_reflow(
        &mut self,
        key: EditorKey,
        input: &Input,
    ) -> Option<bool> {
        if !matches!(input, Input::EditorReflow | Input::Edit(_)) {
            return None;
        }
        let Control::Editor {
            document_id,
            value,
            presentation: Some(_),
            ..
        } = &self.ui.node(key)?.control
        else {
            return None;
        };
        let super::super::Widget::Editor(e) = &self.mounted.get(key)?.widget else {
            return None;
        };
        let source = if let Input::Edit(next) = input {
            next
        } else {
            value
        };
        let range = e.view.selectedRange();
        let anchor = (source.len() <= 8192)
            .then(|| Anchor::new(key, *document_id, source, range.location, range.length));
        if matches!(input, Input::EditorReflow) {
            if anchor.is_none()
                || anchor == self.ui.editor_anchor
                || e.view.hasMarkedText()
                || e.view.string().to_string() != *value
            {
                return Some(false);
            }
            self.ui.editor_anchor = anchor;
            self.ui.commit();
            return Some(true);
        }
        self.ui.editor_anchor = anchor;
        None
    }
}

struct Cached {
    style: ControlStyle,
    presentation: Presentation,
    key: Key,
    selection: NSRange,
    lines: Option<usize>,
    runs: Rc<Layout>,
}

thread_local! {
    static RICH: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

fn cached_runs(source: u64, style: &ControlStyle, p: Presentation) -> Option<Rc<Layout>> {
    RICH.with_borrow(|last| {
        last.as_ref()
            .filter(|c| c.presentation == p && c.style == *style && c.key.digest == source)
            .map(|c| Rc::clone(&c.runs))
    })
}

pub(super) fn for_paint(text: &str, style: &ControlStyle, p: Presentation) -> Rc<Layout> {
    if text.len() <= 8192 {
        if let Some(layout) = cached_runs(digest(text), style, p) {
            return layout;
        }
    }
    Rc::new((p.render)(text, style, p.accent))
}

impl Presentation {
    pub(crate) fn appkit_rows(
        self,
        name: EditorKey,
        document: u64,
        text: &str,
        style: &ControlStyle,
        width: f64,
        limit: usize,
    ) -> Option<usize> {
        if text.is_empty() || text.len() > 8192 || width <= 0. || !width.is_finite() || limit < 2 {
            return None;
        }
        let key = Key {
            font: style.text.font,
            size: style.text.size,
            width,
            limit,
            digest: digest(text),
        };
        let (start, len) = Anchor::selection(name, document, key.digest)
            .unwrap_or_else(|| (text.encode_utf16().count(), 0));
        let selection = NSRange::new(start, len);
        if let Some(lines) = RICH.with_borrow(|last| {
            last.as_ref()
                .filter(|c| {
                    c.key == key
                        && c.style == *style
                        && c.presentation == self
                        && c.selection == selection
                })
                .map(|c| c.lines)
        }) {
            return lines;
        }
        let runs = cached_runs(key.digest, style, self)
            .unwrap_or_else(|| Rc::new((self.render)(text, style, self.accent)));
        let lines = if runs.spans.is_empty() && runs.indents.is_empty() {
            None
        } else {
            objc2::rc::autoreleasepool(|_| {
                measure(style.text, text, width, limit, Some((&runs, selection)))
            })
        };
        RICH.set(Some(Cached {
            style: style.clone(),
            presentation: self,
            key,
            selection,
            lines,
            runs,
        }));
        lines
    }
}
