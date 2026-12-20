use super::*;
use crate::edit::{Display, Presentation, Span};
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSGlyphProperty, NSLayoutManager, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName,
};
use objc2_core_text::CTFont;
use std::{cell::RefCell, ops::Range, ptr::NonNull};

use objc2::AnyThread;

define_class!(
    // SAFETY: The delegate holds only Rust layout state and is local to one text system.
    #[unsafe(super=NSObject)]
    #[name = "PeelEditorLayoutDelegate"]
    #[ivars = Paint]
    pub(super) struct LayoutDelegate;
    // SAFETY: NSObject implements NSObjectProtocol.
    unsafe impl NSObjectProtocol for LayoutDelegate {}
    // SAFETY: TextKit calls the delegate synchronously with its own glyph buffers on the storage owner’s thread.
    unsafe impl NSLayoutManagerDelegate for LayoutDelegate {
        #[unsafe(method(layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:))]
        unsafe fn line_fragment(
            &self,
            _: &objc2_app_kit::NSLayoutManager,
            _: std::ptr::NonNull<NSRect>,
            _: std::ptr::NonNull<NSRect>,
            mut baseline: std::ptr::NonNull<f64>,
            _: &objc2_app_kit::NSTextContainer,
            _: NSRange,
        ) -> bool {
            self.ivars().baseline.get().is_some_and(|offset| {
                // SAFETY: TextKit supplies a writable baseline for the duration of this callback.
                unsafe { *baseline.as_mut() = offset };
                true
            })
        }

        #[unsafe(method(layoutManager:shouldBreakLineByWordBeforeCharacterAtIndex:))]
        fn break_before(&self, _: &NSLayoutManager, index: usize) -> bool {
            self.ivars().indents.try_borrow().map_or(true, |rows| {
                let i = rows
                    .entries
                    .partition_point(|(range, _, _, _)| range.location < index);
                i == 0 || index > rows.entries[i - 1].2
            })
        }

        #[unsafe(method(layoutManager:shouldUseAction:forControlCharacterAtIndex:))]
        fn action(
            &self,
            _: &objc2_app_kit::NSLayoutManager,
            action: objc2_app_kit::NSControlCharacterAction,
            index: usize,
        ) -> objc2_app_kit::NSControlCharacterAction {
            if self.ivars().hidden(index) {
                objc2_app_kit::NSControlCharacterAction::ZeroAdvancement
            } else {
                action
            }
        }

        #[unsafe(method(layoutManager:shouldGenerateGlyphs:properties:characterIndexes:font:forGlyphRange:))]
        unsafe fn generate(
            &self,
            layout: &objc2_app_kit::NSLayoutManager,
            glyphs: std::ptr::NonNull<u16>,
            props: std::ptr::NonNull<objc2_app_kit::NSGlyphProperty>,
            indexes: std::ptr::NonNull<usize>,
            font: &objc2_app_kit::NSFont,
            range: NSRange,
        ) -> usize {
            // SAFETY: Forward the complete callback inputs without keeping any pointers.
            unsafe {
                self.ivars()
                    .generate(layout, glyphs, props, indexes, font, range)
            }
        }
    }
);

impl LayoutDelegate {
    pub(super) fn new() -> Retained<Self> {
        let object = Self::alloc().set_ivars(Paint::default());
        // SAFETY: The allocated NSObject subclass has initialized Rust ivars.
        unsafe { msg_send![super(object), init] }
    }
}

struct Rule {
    units: Range<usize>,
    reveal: Option<Range<usize>>,
    glyph: Option<u16>,
}

impl Rule {
    fn active(&self, selection: NSRange) -> bool {
        self.reveal.as_ref().is_none_or(|outer| {
            if selection.length == 0 {
                selection.location < outer.start || selection.location > outer.end
            } else {
                selection.location >= outer.end
                    || selection.location.saturating_add(selection.length) <= outer.start
            }
        })
    }
}

#[derive(Default)]
pub(super) struct Paint {
    pub dirty: Cell<bool>,
    pub(super) baseline: Cell<Option<f64>>,
    current: Cell<Option<Presentation>>,
    selected: Cell<NSRange>,
    rules: RefCell<Vec<Rule>>,
    indents: RefCell<Indents>,
    updating: Cell<bool>,
}

fn symbol(ch: char, text: TextStyle) -> Option<(Retained<NSFont>, u16)> {
    let mut code = u16::try_from(ch).ok()?;
    let fallback = ["AppleSymbols", "Menlo-Regular"]
        .into_iter()
        .filter_map(|name| {
            NSFont::fontWithName_size(&NSString::from_str(name), f64::from(text.size.max(1)))
        });
    for font in std::iter::once(style::font(text)).chain(fallback) {
        let ct: &CTFont = (*font).as_ref();
        let mut glyph = 0;
        // SAFETY: Both single-element buffers live through this synchronous conversion.
        if unsafe {
            ct.glyphs_for_characters(NonNull::from(&mut code), NonNull::from(&mut glyph), 1)
        } {
            return Some((font, glyph));
        }
    }
    None
}

fn invalidate(layout: &NSLayoutManager, range: NSRange) {
    // SAFETY: The range belongs to this storage, the character count is unchanged and the output range is optional.
    unsafe {
        layout.invalidateGlyphsForCharacterRange_changeInLength_actualCharacterRange(
            range,
            0,
            std::ptr::null_mut(),
        );
        layout.invalidateLayoutForCharacterRange_actualCharacterRange(range, std::ptr::null_mut());
    }
}

impl Paint {
    pub(super) fn hidden(&self, index: usize) -> bool {
        let rules = self.rules.borrow();
        rules
            .get(rules.partition_point(|r| r.units.end <= index))
            .is_some_and(|r| {
                r.units.contains(&index) && r.glyph.is_none() && r.active(self.selected.get())
            })
    }

    pub(super) fn presented(&self) -> bool {
        self.current.get().is_some() || self.baseline.get().is_some()
    }

    pub(super) fn selection(&self, view: &NSTextView) -> bool {
        if self.current.get().is_none() || self.updating.get() || view.hasMarkedText() {
            return false;
        }
        let next = view.selectedRange();
        let prev = self.selected.replace(next);
        if next == prev || self.rules.borrow().is_empty() {
            return false;
        }
        // SAFETY: The editor owns this layout manager while the delegate is installed.
        let Some(layout) = (unsafe { view.layoutManager() }) else {
            return false;
        };
        let len = view.string().length();
        let mut changed = false;
        for rule in self.rules.borrow().iter() {
            if rule.units.end <= len && rule.active(prev) != rule.active(next) {
                changed = true;
                invalidate(&layout, NSRange::new(rule.units.start, rule.units.len()));
            }
        }
        changed && !self.dirty.get()
    }

    pub(super) fn sync(
        &self,
        delegate: &Delegate,
        value: &str,
        presentation: Option<Presentation>,
        control: Option<&ControlStyle>,
        changed: bool,
    ) {
        let view = &delegate.ivars().view;
        if view.hasMarkedText() {
            self.dirty.set(true);
            return;
        }
        let previous = self.current.replace(presentation);
        let dirty = self.dirty.replace(false);
        let height = control
            .and_then(|s| s.line_height)
            .filter(|h| h.is_finite() && *h > 0.);
        let headers = &delegate.ivars().headers;
        if previous == presentation && !changed && !dirty && !headers.needs_reflow(view) {
            let mut indents = self.indents.borrow_mut();
            if indents.entries.is_empty() {
                return;
            }
            let limit = indents.limit(view);
            if (limit - indents.applied).abs() > f64::EPSILON {
                // SAFETY: The unchanged editor still owns the storage used to build these ranges.
                if let Some(storage) = unsafe { view.textStorage() } {
                    self.updating.set(true);
                    storage.beginEditing();
                    indents.apply(&storage, height, limit);
                    storage.endEditing();
                    self.updating.set(false);
                }
            }
            return;
        }
        let styled = previous.is_some() || presentation.is_some();
        if !styled && height.is_none() && self.baseline.get().is_none() {
            return;
        }
        // SAFETY: AppKit owns both objects throughout the main-thread update.
        let (Some(storage), Some(layout)) = (unsafe { (view.textStorage(), view.layoutManager()) })
        else {
            return;
        };
        let default = ControlStyle::default();
        let control = control.unwrap_or(&default);
        let runs = presentation.map_or_else(std::rc::Rc::default, |p| {
            super::measure::for_paint(value, control, p)
        });
        self.updating.set(true);
        self.selected.set(view.selectedRange());

        headers.sync(delegate, value, &runs, control.text, height);
        let body = super::super::apple_text::attributes(control.text);
        let full = NSRange::new(0, storage.length());
        storage.beginEditing();
        if styled {
            // SAFETY: The attributes cover this editor's complete UTF-16 storage.
            unsafe { storage.setAttributes_range(Some(&body), full) };
        }
        self.apply_runs(&storage, value, &runs.spans, control.text, false);
        layout.setUsesFontLeading(height.is_none());
        let base = height.map(|_| paragraph(height, 0., 0.));
        view.setDefaultParagraphStyle(base.as_deref().map(AsRef::as_ref));
        if let Some(style) = base {
            // SAFETY: The attribute covers the complete current UTF-16 storage.
            unsafe {
                storage.addAttribute_value_range(NSParagraphStyleAttributeName, &style, full)
            };
        } else if !styled {
            // SAFETY: Only clear the old fixed line height of this plain editor.
            unsafe { storage.removeAttribute_range(NSParagraphStyleAttributeName, full) };
        }
        let mut rows = self.indents.borrow_mut();
        rows.resolve(value, &runs);
        if !rows.entries.is_empty() {
            let limit = rows.limit(view);
            rows.apply(&storage, height, limit);
        }
        drop(rows);
        if let Some(line) = height {
            headers.heights(|at, rows, bottom| {
                let title = paragraph(Some(line * rows - bottom), 0., 0.);
                // SAFETY: The validated header starts on a code unit in the editor storage.
                unsafe {
                    storage.addAttribute_value_range(
                        NSParagraphStyleAttributeName,
                        &title,
                        NSRange::new(at, 1),
                    )
                };
            });
        }

        self.baseline.set(height.map(|line| {
            let font = style::font(control.text);
            ((line + font.ascender() + font.descender()) * 0.5).round()
        }));
        layout.setDelegate(
            self.presented()
                .then(|| ProtocolObject::from_ref(&*delegate.ivars().paint)),
        );
        storage.endEditing();
        if full.length > 0 {
            invalidate(&layout, full);
        }
        if styled {
            // SAFETY: The attributes contain AppKit keys and values from the editor's plain body style.
            unsafe { view.setTypingAttributes(&body) };
        }
        self.updating.set(false);
    }

    fn apply_runs(
        &self,
        storage: &NSTextStorage,
        value: &str,
        spans: &[Span],
        body: TextStyle,
        measuring: bool,
    ) {
        let mut rules = Vec::new();
        let mut last = 0;
        let mut units = 0;
        let mut attrs = Vec::new();
        for Span {
            range,
            style,
            display,
        } in spans.iter().cloned()
        {
            if measuring
                && matches!(display, Display::Text)
                && style.font == body.font
                && style.size == body.size
            {
                continue;
            }
            let Some(gap) = value.get(last..range.start) else {
                continue;
            };
            let Some(raw) = value.get(range.clone()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let start = units + gap.encode_utf16().count();
            units = start + raw.encode_utf16().count();
            last = range.end;
            let r = NSRange::new(start, units - start);
            if style != body {
                let paint = if let Some((_, a)) = attrs.iter().find(|(s, _)| *s == style) {
                    a
                } else {
                    if attrs.len() == 16 {
                        attrs.clear();
                    }
                    attrs.push((style, super::super::apple_text::attributes(style)));
                    &attrs.last().expect("inserted style").1
                };
                // SAFETY: The source slice above is ordered and converted to this storage's UTF-16 offsets.
                unsafe { storage.setAttributes_range(Some(paint), r) };
            }
            let mut rule = Rule {
                units: start..units,
                reveal: None,
                glyph: None,
            };
            match display {
                Display::Text => continue,
                Display::Hidden => {}
                Display::Delimiter(outer) => {
                    if value.get(outer.clone()).is_none()
                        || outer.start > range.start
                        || outer.end < range.end
                    {
                        continue;
                    }
                    rule.reveal = Some(
                        start - value[outer.start..range.start].encode_utf16().count()
                            ..units + value[range.end..outer.end].encode_utf16().count(),
                    );
                }
                Display::Symbol(ch) => {
                    if !raw.is_ascii() || raw.len() != 1 {
                        continue;
                    }
                    let Some((font, glyph)) = symbol(ch, style) else {
                        continue;
                    };
                    // SAFETY: The symbol font is used on this single validated source unit.
                    unsafe { storage.addAttribute_value_range(NSFontAttributeName, &font, r) };
                    rule.glyph = Some(glyph);
                }
            }
            rules.push(rule);
        }

        self.rules.replace(rules);
    }

    pub(super) fn prepare_measurement(
        &self,
        storage: &NSTextStorage,
        value: &str,
        runs: &edit::Layout,
        body: TextStyle,
        width: f64,
        selection: NSRange,
    ) {
        self.selected.set(selection);
        storage.beginEditing();
        self.apply_runs(storage, value, &runs.spans, body, true);
        let mut rows = self.indents.borrow_mut();
        rows.resolve(value, runs);
        rows.apply(storage, None, width * 0.85);
        storage.endEditing();
    }

    pub(super) unsafe fn generate(
        &self,
        layout: &NSLayoutManager,
        glyphs: NonNull<u16>,
        props: NonNull<NSGlyphProperty>,
        indexes: NonNull<usize>,
        font: &NSFont,
        range: NSRange,
    ) -> usize {
        if range.length == 0 {
            return 0;
        }
        let rules = self.rules.borrow();
        if rules.is_empty() {
            return 0;
        }
        // SAFETY: TextKit supplies three arrays of range.length elements. Only read these inputs during its callback.
        let positions = unsafe { std::slice::from_raw_parts(indexes.as_ptr(), range.length) };
        let selected = self.selected.get();
        let mut changed = None;
        for (i, &at) in positions.iter().enumerate() {
            let Some(rule) = rules.get(rules.partition_point(|r| r.units.end <= at)) else {
                continue;
            };
            if !rule.units.contains(&at) || !rule.active(selected) {
                continue;
            }
            let (ids, flags) = changed.get_or_insert_with(|| {
                // SAFETY: Both buffers are valid for the callback's entire glyph range.
                unsafe {
                    (
                        std::slice::from_raw_parts(glyphs.as_ptr(), range.length).to_vec(),
                        std::slice::from_raw_parts(props.as_ptr(), range.length).to_vec(),
                    )
                }
            });
            if let Some(glyph) = rule.glyph {
                ids[i] = glyph;
                flags[i] = NSGlyphProperty::empty();
            } else {
                ids[i] = u16::MAX;
                flags[i] = NSGlyphProperty::ControlCharacter;
            }
        }
        let Some((mut ids, mut flags)) = changed else {
            return 0;
        };
        // SAFETY: Preserve the supplied character mapping and install exactly the requested number of glyphs.
        unsafe {
            layout.setGlyphs_properties_characterIndexes_font_forGlyphRange(
                NonNull::from(&mut ids[0]),
                NonNull::from(&mut flags[0]),
                indexes,
                font,
                range,
            )
        };
        range.length
    }
}

fn paragraph(height: Option<f64>, first: f64, wrapped: f64) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    if let Some(line) = height {
        style.setMinimumLineHeight(line);
        style.setMaximumLineHeight(line);
    }
    style.setFirstLineHeadIndent(first);
    style.setHeadIndent(wrapped);
    style
}

#[derive(Default)]
struct Indents {
    entries: Vec<(NSRange, edit::Indent, usize, bool)>,
    widest: f64,
    applied: f64,
}

impl Indents {
    fn limit(&self, view: &NSTextView) -> f64 {
        // SAFETY: The view owns its text container for this synchronous layout update.
        let width = unsafe { view.textContainer() }.map_or(0., |c| {
            c.containerSize().width - 2. * c.lineFragmentPadding()
        });
        self.widest.min(width.max(0.) * 0.85)
    }

    fn resolve(&mut self, value: &str, runs: &edit::Layout) {
        let indents = &runs.indents;
        self.entries.clear();
        self.widest = 0.;
        let mut pos = 0;
        let mut start = 0;
        for indent in indents.iter().cloned() {
            let Some(gap) = value.get(pos..indent.start) else {
                continue;
            };
            if indent.start != 0 && !value[..indent.start].ends_with('\n')
                || !indent.first_line.is_finite()
                || !indent.continuation.is_finite()
            {
                continue;
            }
            let Some(line) = value[indent.start..].split_inclusive('\n').next() else {
                continue;
            };
            start += gap.encode_utf16().count();
            let len = line.encode_utf16().count();
            self.widest = self.widest.max(indent.continuation);
            pos = indent.start + line.len();
            let prefix = value
                .get(indent.start..indent.body)
                .filter(|s| s.len() <= line.len())
                .unwrap_or_default();
            let body = start + prefix.encode_utf16().count();
            let last = runs
                .headers
                .binary_search_by_key(&pos, |h| h.body.end)
                .is_ok();
            self.entries
                .push((NSRange::new(start, len), indent, body, last));
            start += len;
        }
    }

    fn apply(&mut self, storage: &NSTextStorage, height: Option<f64>, limit: f64) {
        self.applied = limit;
        let mut previous = None;
        for (range, indent, _, last) in &self.entries {
            let end = indent.continuation.clamp(0., limit);
            let first = (indent.first_line - (indent.continuation - end)).max(0.);
            let style = match &previous {
                Some((a, b, tail, style)) if *a == first && *b == end && tail == last => style,
                _ => {
                    let row = paragraph(height, first, end);
                    if *last {
                        row.setParagraphSpacing(height.unwrap_or_default() * 0.5);
                    }
                    &previous.insert((first, end, *last, row)).3
                }
            };
            // SAFETY: Each range uses the unchanged editor's UTF-16 offsets determined during resolve.
            unsafe {
                storage.addAttribute_value_range(NSParagraphStyleAttributeName, style, *range)
            };
        }
    }
}
