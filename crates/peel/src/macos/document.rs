use super::{apple_text, gutter::Gutter, style::color};
use crate::{ControlStyle, Rgb, TextSnapshot, Theme};
use objc2::{define_class, msg_send, rc::Retained, ClassType, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSButton, NSScrollView, NSText, NSTextView};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSRange, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};

mod activity;
mod flow;
mod jump;
pub(super) mod lines;
#[cfg(feature = "webview")]
mod media;
pub(super) mod outline;
mod paragraphs;
mod position;
mod snippets;
pub(super) use paragraphs::fit_paragraphs;

define_class!(
    // SAFETY: A read-only AppKit document. Size changes occur on the main thread.
    #[unsafe(super=NSTextView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelDocumentView"]
    struct DocumentView;

    impl DocumentView {
        #[unsafe(method_id(accessibilityChildren))]
        fn accessible_children(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSTextView returns its native text attachments on the main thread.
            let original: Option<Retained<NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            let mut items = original.as_ref().map_or_else(Vec::new, |values| values.to_vec());
            let mut known: std::collections::HashSet<_> = items.iter().map(Retained::as_ptr).collect();
            for view in self.subviews().to_vec() {
                if let Some(cell) = snippets::accessible_cell(&view) {
                    if known.insert(Retained::as_ptr(&cell)) { items.push(cell); }
                    continue;
                }
                if view.downcast_ref::<TextPress>().is_none() || view.isHidden() || !view.isAccessibilityElement() {
                    continue;
                }
                let item: Retained<objc2::runtime::AnyObject> =
                    Retained::into_super(Retained::into_super(Retained::into_super(view)));
                if known.insert(Retained::as_ptr(&item)) {
                    items.push(item);
                }
            }
            if items.is_empty() { original } else { Some(NSArray::from_retained_slice(&items)) }
        }

        #[unsafe(method(scrollPoint:))]
        fn scroll_to(&self, point: NSPoint) {
            // SAFETY: Forward this document's scroll request before reading its viewport.
            unsafe { let _: () = msg_send![super(self), scrollPoint: point]; }
            snippets::place(self);
        }

        #[unsafe(method(viewWillDraw))]
        fn prepare(&self) {
            snippets::place(self);
            // SAFETY: Forward to the view before AppKit displays its descendants.
            unsafe { let _: () = msg_send![super(self), viewWillDraw]; }
        }

        #[unsafe(method(textContainerOrigin))]
        fn content_origin(&self) -> NSPoint {
            // SAFETY: AppKit owns the installed text system. Its origin is only moved by this document's own offset.
            let mut point: NSPoint = unsafe { msg_send![super(self), textContainerOrigin] };
            if point.x > self.textContainerInset().width && flow::uses_columns(self) {
                point.x = self.textContainerInset().width;
            }
            let offset = lines::offset(self);
            NSPoint::new(point.x + offset.x, point.y + offset.y)
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, rect: NSRect) {
            let outline = outline::current(self);
            if outline.is_some() {
                objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
            }
            // SAFETY: AppKit supplied this dirty rect, and the clip only applies within this draw pass.
            unsafe { let _: () = msg_send![super(self), drawRect: rect]; }
            if let Some(margins) = flow::margins(self, rect) {
                objc2_app_kit::NSGraphicsContext::saveGraphicsState_class();
                margins.addClip();
                self.drawViewBackgroundInRect(rect);
                objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
            }
            if let Some(item) = outline {
                objc2_app_kit::NSGraphicsContext::restoreGraphicsState_class();
                outline::draw(self, item);
            }
        }

        #[cfg(feature = "test-support")]
        #[unsafe(method(peelScrollCode:by:))]
        fn scroll_code(&self, point: NSPoint, amount: f64) -> bool {
            flow::scroll(self, point, amount)
        }

        #[unsafe(method(drawViewBackgroundInRect:))]
        fn draw_background(&self, rect: NSRect) {
            // SAFETY: Forward to the superclass before drawing decorations above its fill.
            unsafe { let _: () = msg_send![super(self), drawViewBackgroundInRect: rect]; }
            super::decoration::draw(self, rect);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &objc2_app_kit::NSEvent) {
            // SAFETY: Forward the event to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), mouseMoved: event]; }
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            super::reveal::moved(self, Some(at));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &objc2_app_kit::NSEvent) {
            // SAFETY: Forward the event to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), mouseExited: event]; }
            super::reveal::follow(self);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &objc2_app_kit::NSEvent) {
            if flow::wheel(self, event) { return; }
            // SAFETY: Forward the event to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), scrollWheel: event]; }
            super::reveal::follow(self);
        }

        #[unsafe(method(copy:))]
        fn copy(&self, sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = super::reveal::copied(self) {
                super::transfer::copy_text(&objc2_app_kit::NSPasteboard::generalPasteboard(), &text);
                return;
            }
            // SAFETY: Forward the copy to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), copy: sender]; }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: Forward to the superclass exactly once.
            let became: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if became {
                super::reveal::focus(self, Some(self.selectedRange().location));
            }
            became
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: Forward to the superclass exactly once.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned {
                super::reveal::focus(self, None);
            }
            resigned
        }

        #[unsafe(method(setSelectedRanges:affinity:stillSelecting:))]
        fn select_ranges(
            &self,
            ranges: &objc2_foundation::NSArray,
            affinity: objc2_app_kit::NSSelectionAffinity,
            still: bool,
        ) {
            // SAFETY: Forward the selection to the superclass exactly once.
            unsafe {
                let _: () = msg_send![
                    super(self),
                    setSelectedRanges: ranges,
                    affinity: affinity,
                    stillSelecting: still
                ];
            }
            let focused = self.window().and_then(|w| w.firstResponder()).is_some_and(|r| {
                r.downcast_ref::<DocumentView>().is_some_and(|view| std::ptr::eq(view, self))
            });
            if focused {
                super::reveal::focus(self, Some(self.selectedRange().location));
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn resize(&self, size: NSSize) {
            let pin_top = self.frame().size.width != size.width && {
                let before = self.visibleRect();
                before.size.height > 0. && before.origin.y == 0.
                    && self.bounds().size.height > before.size.height
            };
            // SAFETY: Forward the original size to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), setFrameSize: size]; }
            if pin_top && self.visibleRect().origin.y > 0. {
                self.scrollPoint(NSPoint::new(0., 0.));
            }
        }
    }
);

define_class!(
    // SAFETY: A borderless button over a document action. Focus changes occur on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelTextPress"]
    #[ivars=Cell<Option<activity::Marker>>]
    struct TextPress;

    impl TextPress {
        #[unsafe(method(drawRect:))]
        fn draw(&self, rect: NSRect) {
            // SAFETY: Forward the dirty rectangle to the native button before its disclosure.
            unsafe { let _: () = msg_send![super(self), drawRect: rect]; }
            self.draw_disclosure();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.isEnabled() && self.isAccessibilityElement() && !self.isHiddenOrHasHiddenAncestor()
                && self.window().is_some() && self.target().is_some_and(|target| {
                    // SAFETY: This mounted button's delegate implements its peelTextPress: selector.
                    unsafe { self.sendAction_to(self.action(), Some(&target)) }
                })
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: Forward to the superclass exactly once.
            let became: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if became {
                super::reveal::focus_press(self);
            }
            became
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: Forward to the superclass exactly once.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned {
                super::reveal::blur_press(self);
            }
            resigned
        }
    }
);

pub(super) fn focus_choice(button: &NSButton) {
    if button.isAccessibilityElement() {
        if let Some(window) = button.window() {
            window.makeFirstResponder(Some(button));
        }
    }
}

pub(super) fn is_document(responder: &objc2_app_kit::NSResponder) -> bool {
    responder.downcast_ref::<DocumentView>().is_some()
}

pub(super) fn key_input(event: &objc2_app_kit::NSEvent) -> Option<crate::DocumentKey> {
    use crate::DocumentKey;
    use objc2_app_kit::{NSEventModifierFlags as Mod, NSPasteboard, NSPasteboardTypeString};
    let flags = event.modifierFlags();
    let control = flags.contains(Mod::Control);
    let alt = flags.contains(Mod::Option);
    let shift = flags.contains(Mod::Shift);
    let chars = event.charactersIgnoringModifiers()?.to_string();
    if flags.contains(Mod::Command) {
        if !control && !alt && shift && matches!(event.keyCode(), 115 | 119) {
            return Some(DocumentKey::Key {
                name: if event.keyCode() == 115 {
                    "scrolltop"
                } else {
                    "scrollbottom"
                }
                .into(),
                shift,
                control,
                alt,
            });
        }
        if !control && !alt && !shift && chars == "v" {
            // SAFETY: AppKit exports this pasteboard string constant. Read
            // only on explicit Paste into a focused, opted-in document.
            let text = NSPasteboard::generalPasteboard()
                .stringForType(unsafe { NSPasteboardTypeString })?;
            return Some(DocumentKey::Paste(text.to_string()));
        }
        return None;
    }
    let mut scratch = [0; 4];
    let name = if let Some(key) = super::named_key(event.keyCode()) {
        key.name(&mut scratch)?
    } else if event.keyCode() == 49 && control {
        "space"
    } else if control || alt {
        &chars
    } else {
        let text = event.characters()?.to_string();
        return (!text.is_empty()).then_some(DocumentKey::Text(text));
    };
    Some(DocumentKey::Key {
        name: name.into(),
        shift,
        control,
        alt,
    })
}

impl Drop for Document {
    fn drop(&mut self) {
        outline::forget(&self.view);
        snippets::forget(&self.view);
        super::reveal::forget(&self.view);
    }
}

fn action_icon<A>(action: &crate::TextAction<A>) -> Option<(&'static [u8], u16)> {
    let style = &action.button.as_ref()?.style;
    style
        .icon_only
        .then_some((style.svg?, style.svg_size.unwrap_or(16)))
}

struct Anchor {
    icon: Option<(&'static [u8], u16)>,
    id: u64,
    range: std::ops::Range<usize>,
    name: String,
    expanded: Option<bool>,
    selected: Option<bool>,
}

impl Anchor {
    fn matches<A>(&self, action: &crate::TextAction<A>) -> bool {
        self.id == action.id()
            && self.range == action.utf16
            && self.name == action.name
            && self.expanded == action.expanded
            && self.selected == action.selected
            && self.icon == action_icon(action)
    }
}

pub(super) struct Document {
    pub scroll: Retained<NSScrollView>,
    overlay: Option<crate::ScrollbarStyle>,
    recolor: Cell<bool>,
    pub view: Retained<NSTextView>,
    links: RefCell<Vec<Anchor>>,
    presses: RefCell<Vec<Retained<NSButton>>>,
    icons: RefCell<std::rc::Rc<[super::reveal::Icon]>>,
    jump: RefCell<Option<Retained<jump::Jump>>>,
    #[cfg(feature = "webview")]
    media: media::Previews,
    shown: RefCell<Option<TextSnapshot>>,
    search: RefCell<crate::search::Selection>,
    gutter: RefCell<Option<Retained<Gutter>>>,
    footer: std::cell::OnceCell<Retained<super::area::Page>>,
    footer_height: Cell<u16>,
    footer_changed: Cell<bool>,
    fill: Cell<Option<Rgb>>,
    padding: Cell<(u16, u16)>,
    line_height: Cell<Option<f64>>,
    lines: Option<Retained<lines::Lines>>,
}

impl Document {
    #[cfg(feature = "webview")]
    pub(super) fn adopt_widgets(&self, previous: &Self, next: &TextSnapshot) {
        self.media.adopt_widgets(&previous.media, next);
    }

    pub(super) fn refresh_theme(&mut self, style: Option<crate::ScrollbarStyle>) {
        self.overlay = style;
        self.recolor.set(true);
    }

    pub fn new(_mtm: MainThreadMarker, overlay: Option<crate::ScrollbarStyle>) -> Self {
        // SAFETY: Use AppKit's text view factory on the subclass, on the main thread.
        let scroll: Retained<NSScrollView> =
            unsafe { msg_send![DocumentView::class(), scrollableTextView] };
        let view = scroll
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .expect("AppKit scrollable text view");
        debug_assert!(view.downcast_ref::<DocumentView>().is_some());
        // SAFETY: This is the new scroll view's attached document view.
        let lines = unsafe { view.layoutManager() }.map(|layout| {
            layout.setAllowsNonContiguousLayout(true);
            lines::Lines::attach(&layout)
        });
        view.setEditable(false);
        view.setSelectable(true);
        view.setRichText(true);
        view.setDisplaysLinkToolTips(false);
        // SAFETY: An empty link style preserves the document's styled runs.
        unsafe { view.setLinkTextAttributes(Some(&objc2_foundation::NSDictionary::new())) };

        view.setTextContainerInset(NSSize::new(12., 10.));
        Self {
            overlay,
            recolor: Cell::new(false),
            scroll,
            view,
            links: RefCell::default(),
            presses: RefCell::default(),
            icons: RefCell::default(),
            jump: RefCell::default(),
            #[cfg(feature = "webview")]
            media: media::Previews::default(),
            shown: RefCell::default(),
            search: RefCell::default(),
            gutter: RefCell::default(),
            footer: Default::default(),
            footer_height: Cell::default(),
            footer_changed: Cell::default(),
            fill: Cell::default(),
            padding: Cell::new((12, 10)),
            line_height: Cell::default(),
            lines,
        }
    }

    pub(super) fn footer(&self) -> Option<&Retained<super::area::Page>> {
        self.footer.get().filter(|_| self.footer_height.get() > 0)
    }

    pub(super) fn set_footer(
        &self,
        height: u16,
        key: crate::Key,
        origin: crate::Rect,
        fills: &[crate::Background],
        changed: bool,
    ) {
        let resized = self.footer_height.replace(height) != height;
        self.footer_changed.set(resized);
        if height == 0 {
            if let Some(page) = self.footer.get().filter(|_| resized) {
                page.removeFromSuperview();
            }
            return;
        }
        let page = self
            .footer
            .get_or_init(|| super::area::Page::new_page(self.view.mtm()));
        if resized {
            self.view.addSubview(page);
        }
        if changed || resized {
            page.update_fills(
                fills
                    .iter()
                    .filter(|fill| fill.header_of == Some(key))
                    .map(|fill| {
                        let b = fill.bounds;
                        crate::Background {
                            bounds: crate::Rect {
                                x: b.x - origin.x,
                                y: b.y - origin.y,
                                ..b
                            },
                            header_of: None,
                            ..*fill
                        }
                    })
                    .collect(),
            );
        }
    }

    fn place_footer(&self, units: usize) {
        let footer = self.footer();
        if footer.is_none() && !self.footer_changed.get() {
            return;
        }
        // SAFETY: The text view owns both objects during main-thread layout.
        let (Some(layout), Some(container)) =
            (unsafe { (self.view.layoutManager(), self.view.textContainer()) })
        else {
            return;
        };
        if units > 0 {
            layout.ensureLayoutForCharacterRange(NSRange::new(units - 1, 1));
        }
        let used = layout.usedRectForTextContainer(&container);
        let mut end = used.origin.y + used.size.height;
        if footer.is_some()
            && layout.extraLineFragmentTextContainer().as_deref() == Some(&*container)
        {
            end = end.min(layout.extraLineFragmentRect().origin.y);
        }
        let scale = self.view.window().map_or(2., |w| w.backingScaleFactor());
        let origin = self.view.textContainerOrigin().y;
        let y = ((origin + end) * scale).ceil() / scale;
        let size = self.view.frame().size;
        let height = f64::from(self.footer_height.get());
        if let Some(page) = footer {
            page.setFrame(NSRect::new(
                NSPoint::new(0., y),
                NSSize::new(size.width, height),
            ));
        }
        let minimum = self.scroll.contentSize().height;
        let below = 2. * self.view.textContainerInset().height - origin;
        let bottom = (y + height + below).max(minimum);
        let text: &NSText = &self.view;
        text.setMinSize(NSSize::new(
            text.minSize().width,
            if footer.is_some() { bottom } else { minimum },
        ));
        self.view.setFrameSize(NSSize::new(size.width, bottom));
    }

    pub fn set_reveals(&self, reveals: &std::rc::Rc<[crate::HoverReveal]>, edited: Option<usize>) {
        super::reveal::set(&self.view, reveals, edited, &self.icons.borrow());
    }

    fn line_y(&self, at: usize) -> Option<f64> {
        // SAFETY: This attached text view owns both objects and is only
        // accessed on the main thread, outside a storage edit.
        let (layout, container) =
            unsafe { (self.view.layoutManager()?, self.view.textContainer()?) };
        if at >= self.view.string().length() {
            return None;
        }
        let glyph = layout.glyphIndexForCharacterAtIndex(at);
        let rect =
            layout.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
        Some(self.view.textContainerOrigin().y + rect.origin.y)
    }

    fn reveal(&self, next: &TextSnapshot, style: Option<&ControlStyle>, replaced: bool) {
        let text: &NSText = &self.view;
        let target = self.search.borrow_mut().update(next, style, replaced, || {
            let selection = text.selectedRange();
            selection.location..selection.location + selection.length
        });
        let matched = self.search.borrow().displayed_match();
        let framed = outline::update(
            &self.view,
            style,
            next.utf16_len(),
            matched,
            self.gutter.borrow().as_deref(),
        );
        if let Some(target) = target {
            let range = NSRange::new(target.start, target.len());
            if !framed {
                text.setSelectedRange(range);
            }
            text.scrollRangeToVisible(range);
            flow::reveal(&self.view, range);
        }
    }

    fn focused_press<A>(&self, actions: &[crate::TextAction<A>]) -> Option<(usize, usize)> {
        let responder = self.view.window()?.firstResponder()?;
        let button = responder.downcast_ref::<NSButton>()?;
        let from = self
            .presses
            .borrow()
            .iter()
            .position(|p| std::ptr::eq(&**p, button))?;
        let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
        let to = actions.iter().position(|a| a.id() == id)?;
        Some((from, to))
    }

    fn place_presses<A>(
        &self,
        actions: &[crate::TextAction<A>],
        rebuild: bool,
        moved: bool,
        focus: Option<(usize, usize)>,
    ) {
        let mut presses = self.presses.borrow_mut();
        if !rebuild && !moved && presses.len() == actions.len() {
            return;
        }
        if rebuild {
            for icon in self.icons.borrow().iter() {
                icon.reset();
            }
        }
        let delegate = self.view.delegate();
        let target: Option<&objc2::runtime::AnyObject> = delegate.as_deref().map(AsRef::as_ref);
        while presses.len() < actions.len() {
            let press = TextPress::create(&self.view, target);
            self.view.addSubview(&press);
            presses.push(press);
        }
        if let Some((from, to)) = focus {
            presses.swap(from, to);
        }
        for old in presses.drain(actions.len()..) {
            old.removeFromSuperview();
        }
        for (press, action) in presses.iter().zip(actions) {
            press.setTag(isize::from_ne_bytes(action.id().to_ne_bytes()));
            press.setAccessibilityLabel(Some(&NSString::from_str(&action.name)));
            press.setAccessibilityElement(!action.name.is_empty());
            press.setAccessibilitySelected(action.selected.unwrap_or(false));
            press.setAccessibilityExpanded(action.expanded.unwrap_or(false));
        }
        if rebuild {
            *self.icons.borrow_mut() = presses
                .iter()
                .zip(actions)
                .filter_map(|(press, action)| {
                    let (svg, size) = action_icon(action)?;
                    super::reveal::Icon::new(press, action.utf16.clone(), svg, size)
                })
                .collect();
        }
        // SAFETY: The attached view owns its text system on the main thread.
        let (Some(layout), Some(container)) =
            (unsafe { (self.view.layoutManager(), self.view.textContainer()) })
        else {
            return;
        };
        let origin = self.view.textContainerOrigin();
        let length = self.view.string().length();
        for (press, action) in presses.iter().zip(actions) {
            let range = action.utf16.clone();
            if range.is_empty() || range.end > length {
                press.setHidden(true);
                continue;
            }
            // SAFETY: A null actual-range pointer is allowed; the range is in bounds.
            let glyphs = unsafe {
                layout.glyphRangeForCharacterRange_actualCharacterRange(
                    NSRange::new(range.start, range.len()),
                    std::ptr::null_mut(),
                )
            };
            let mut line = NSRange::new(0, 0);
            // SAFETY: The glyph index is inside the laid-out range and the out range outlives the call.
            unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyphs.location, &mut line);
            }
            let end = (glyphs.location + glyphs.length).min(line.location + line.length);
            let first = NSRange::new(glyphs.location, end.saturating_sub(glyphs.location).max(1));
            let bounds = layout.boundingRectForGlyphRange_inTextContainer(first, &container);
            press.setHidden(false);
            let mut frame = NSRect::new(
                NSPoint::new(origin.x + bounds.origin.x, origin.y + bounds.origin.y),
                bounds.size,
            );
            if let Some(mark) = super::decoration::reach(&self.view, range.start) {
                frame = objc2_foundation::NSUnionRect(frame, mark);
            }
            let marker = action.expanded.and_then(|open| {
                let inset = super::decoration::icon_line_end(&self.view, range.start)?;
                activity::fit_line(&layout, glyphs.location, origin.y, &mut frame);
                Some(activity::Marker {
                    open,
                    color: action.arrow,
                    end: origin.x + container.size().width - container.lineFragmentPadding()
                        + inset,
                    middle: super::decoration::cap_middle_in_view(&self.view, range.start)?,
                })
            });
            press
                .downcast_ref::<TextPress>()
                .expect("document action")
                .place(frame, marker);
        }
    }

    pub fn sync<A>(
        &self,
        name: &NSString,
        next: &TextSnapshot,
        actions: &[crate::TextAction<A>],
        theme: Option<Theme>,
        style: Option<&ControlStyle>,
        frame: NSRect,
    ) -> Option<usize> {
        self.view.setAccessibilityLabel(Some(name));
        if let Some((fill, ink)) = style.and_then(|s| Some((s.selection?, s.text.foreground?))) {
            super::style::select_with(&self.view, fill, &color(ink));
        }
        let mut shown = self.shown.borrow_mut();
        let text: &NSText = &self.view;
        let recolor = self.recolor.replace(false);
        self.sync_jump(style.and_then(|s| s.scroll_to_end), theme, recolor);
        let delta = shown.as_ref().filter(|_| !recolor).and_then(|prev| {
            next.appended_since(prev)
                .map(|start| (start, prev.utf16_len()))
        });
        let fill = style
            .and_then(|s| s.fill)
            .or_else(|| theme.map(|theme| theme.surface));
        if self.fill.replace(fill) != fill {
            let background = fill.map_or_else(objc2_app_kit::NSColor::textBackgroundColor, color);
            self.view.setBackgroundColor(&background);
            self.scroll.setBackgroundColor(&background);
        }
        let padding = style.and_then(|s| s.text_padding).unwrap_or((12, 10));
        let shift = style.map_or(0, |s| s.text_shift);
        let layout = next.layout();
        let moved = self.lines.as_ref().is_some_and(|l| l.update(shift, layout));
        let inset_changed = moved || self.padding.get() != padding;
        let horizontal = style.is_some_and(|s| s.horizontal_scroll);
        let wrap_changed = text.isHorizontallyResizable() != horizontal;
        let line_height = style.and_then(|s| s.line_height);
        let height_changed =
            self.line_height.replace(line_height) != line_height && next.line_numbers().is_some();
        let resize = self.scroll.frame() != frame
            || inset_changed
            || wrap_changed
            || height_changed
            || self.footer_changed.get();
        #[cfg(feature = "webview")]
        let resize = resize || self.media.needs_layout();
        let unchanged = delta.is_some_and(|(_, units)| units == next.utf16_len());
        let mut links = self.links.borrow_mut();
        let relink = (!links.is_empty() || !actions.is_empty())
            && (delta.is_none()
                || links.len() != actions.len()
                || !links
                    .iter()
                    .zip(actions)
                    .all(|(anchor, action)| anchor.matches(action)));
        if unchanged
            && !resize
            && shown
                .as_ref()
                .is_some_and(|old| old.final_snippets_before != next.final_snippets_before)
        {
            flow::sync(&self.view, next);
            snippets::set(&self.view, next, self.overlay);
            *shown = Some(next.clone());
        }
        if unchanged && !resize && !relink {
            self.reveal(next, style, false);
            return None;
        }
        let previous = shown.as_ref().filter(|prev| next.same_document(prev));
        if previous.is_none() {
            if let Some(old) = shown.as_ref() {
                self.remember_text(old);
            }
        }
        let visible = self.scroll.documentVisibleRect();
        let selection = text.selectedRange();
        let focus = previous.and_then(|_| self.focused_press(actions));
        let pin = focus.and_then(|(from, to)| {
            let offset = self.line_y(links[from].range.start)? - visible.origin.y;
            (offset >= 0. && offset < visible.size.height).then_some((to, offset))
        });
        let follow = pin.is_none()
            && selection.length == 0
            && visible.origin.y + visible.size.height >= self.view.bounds().size.height - 1.;
        let anchor = previous.and_then(|prev| {
            if follow || (delta.is_some() && !resize) || prev.utf16_len() == 0 {
                return None;
            }
            if selection.length > 0 {
                if let Some(y) = self.line_y(selection.location) {
                    if y >= visible.origin.y && y < visible.origin.y + visible.size.height {
                        return Some((selection.location, y - visible.origin.y));
                    }
                }
            }
            let x = f64::from(self.padding.get().0) + 1.;
            let at = self
                .view
                .characterIndexForInsertionAtPoint(NSPoint::new(x, visible.origin.y + 8.));
            if at >= prev.utf16_len() {
                return None;
            }
            Some((at, self.line_y(at)? - visible.origin.y))
        });
        if inset_changed {
            let y = f64::from(padding.1) + lines::space(layout).0;
            self.view
                .setTextContainerInset(NSSize::new(padding.0.into(), y));
            self.view.invalidateTextContainerOrigin();
            self.padding.set(padding);
        }
        if resize {
            self.scroll.setFrame(frame);
            self.scroll.layoutSubtreeIfNeeded();
        }
        if wrap_changed {
            self.scroll
                .setHasHorizontalScroller(horizontal && self.overlay.is_none());
            text.setHorizontallyResizable(horizontal);
            // SAFETY: The attached view owns this container on the main thread.
            if let Some(container) = unsafe { self.view.textContainer() } {
                container.setWidthTracksTextView(!horizontal);
                if horizontal {
                    let limit = text.maxSize().height;
                    let size = NSSize::new(limit, limit);
                    text.setMaxSize(size);
                    container.setContainerSize(size);
                } else {
                    self.view.setFrameSize(NSSize::new(
                        self.scroll.contentSize().width,
                        self.view.frame().size.height,
                    ));
                }
            }
        }
        if !unchanged {
            flow::sync(&self.view, next);
        }
        let mut fit_from = resize.then_some(0);
        let mut selected = selection;
        let mut restore = anchor;
        let edited = (!unchanged).then(|| delta.map_or(0, |(_, units)| units));
        if !unchanged || height_changed || relink {
            if let Some(gutter) = self.gutter.take() {
                gutter.removeFromSuperview();
            }
            // SAFETY: The retained scroll view owns the AppKit text system.
            let storage = unsafe { self.view.textStorage() }.expect("native document storage");
            if !unchanged {
                if let Some(prev) = previous.filter(|_| delta.is_none()) {
                    let start = selection.location;
                    selected = next
                        .remap_utf16(prev, start..start.saturating_add(selection.length))
                        .map_or(NSRange::new(0, 0), |r| NSRange::new(r.start, r.len()));
                    restore = anchor
                        .and_then(|(at, dy)| Some((next.remap_utf16(prev, at..at)?.start, dy)));
                    if let Some(part) = next.retained_fragment(prev).filter(|_| {
                        !recolor && next.line_numbers().is_none() && prev.line_numbers().is_none()
                    }) {
                        let (end, replace) = (part.new.0, part.old.1);
                        if end != part.old.0
                            || *next.range(0..end) != *prev.range(0..end)
                            || *next.runs_in(0..end) != *prev.runs_in(0..end)
                        {
                            apple_text::replace(
                                &storage,
                                next,
                                0..end,
                                NSRange::new(0, replace),
                                theme,
                            );
                            fit_from = Some(0);
                        }
                        let tail = part.new.0 + part.bytes;
                        let remove = prev.utf16_len() - (part.old.1 + part.units);
                        fit_from.get_or_insert(part.new.1 + part.units);
                        if tail < next.byte_len() || remove != 0 {
                            apple_text::replace(
                                &storage,
                                next,
                                tail..next.byte_len(),
                                NSRange::new(part.new.1 + part.units, remove),
                                theme,
                            );
                        }
                    } else {
                        apple_text::update(&storage, next, None, theme);
                        fit_from = None;
                    }
                } else {
                    if previous.is_none() {
                        selected = NSRange::new(0, 0);
                    }
                    apple_text::update(&storage, next, delta, theme);
                    fit_from = fit_from.filter(|_| delta.is_some());
                }
            }
            if !unchanged && next.introduces_fragment(previous) {
                storage.ensureAttributesAreFixedInRange(NSRange::new(0, storage.length()));
            }
            if relink {
                links.clear();
                links.extend(actions.iter().map(|a| Anchor {
                    icon: action_icon(a),
                    id: a.id(),
                    range: a.utf16.clone(),
                    name: a.name.clone(),
                    expanded: a.expanded,
                    selected: a.selected,
                }));
                // SAFETY: Text storage and document actions both use UTF-16 offsets.
                unsafe {
                    let key = objc2_app_kit::NSLinkAttributeName;
                    storage.beginEditing();
                    storage.removeAttribute_range(key, NSRange::new(0, storage.length()));
                    for Anchor { id, range, .. } in links.iter() {
                        if !range.is_empty() && range.end <= storage.length() {
                            storage.addAttribute_value_range(
                                key,
                                &NSString::from_str(&format!("peel:{id}")),
                                NSRange::new(range.start, range.len()),
                            );
                        }
                    }
                    storage.endEditing();
                }
            }
            if let Some(numbers) = next.line_numbers() {
                self.gutter.replace(Some(Gutter::attach(
                    &self.view,
                    &storage,
                    numbers,
                    line_height,
                )));
            }
            text.setSelectedRange(selected);
        }
        if horizontal && (wrap_changed || !unchanged || resize) {
            // SAFETY: The view owns this TextKit container and its storage.
            let parts = unsafe { (self.view.textContainer(), self.view.textStorage()) };
            if let (Some(container), Some(storage)) = parts {
                let limit = text.maxSize().height;
                let width = self
                    .gutter
                    .borrow()
                    .as_ref()
                    .and_then(|g| g.unwrapped_width(&storage))
                    .map_or(limit, |width| {
                        width.max(self.scroll.contentSize().width).min(limit)
                    });
                if container.size().width != width {
                    container.setContainerSize(NSSize::new(width, limit));
                }
            }
        }
        if let Some(from) = fit_from {
            // SAFETY: The attached view retains its storage and no edit is active.
            if let Some(storage) = unsafe { self.view.textStorage() } {
                fit_paragraphs(&storage, next, from);
            }
        }
        let pin = pin.map(|(index, offset)| (actions[index].utf16.start, offset));
        let reading = pin.or(restore).map_or(0, |(at, _)| at + 1);
        self.finish_layout_through(
            actions
                .iter()
                .map(|a| a.utf16.end)
                .fold(reading, usize::max),
        );
        self.place_presses(actions, relink, resize || !unchanged, focus);
        if resize || !unchanged {
            #[cfg(feature = "webview")]
            if resize || delta.is_none_or(|(_, from)| next.has_media_since(from)) {
                self.media.sync(&self.view, next, fill);
            }
            if self.footer().is_some() && (previous.is_none() || follow) {
                text.scrollRangeToVisible(NSRange::new(next.utf16_len(), 0));
            }
            self.place_footer(next.utf16_len());
        }
        if let Some(gutter) = self.gutter.borrow().as_ref() {
            gutter.layout_dividers(&self.view, self.scroll.contentSize().width);
        }
        if horizontal {
            text.sizeToFit();
        }
        let x = if horizontal && previous.is_some() {
            visible.origin.x
        } else {
            0.
        };
        let keep_top = unchanged && visible.origin.y == 0. && selection.length == 0;
        if let Some((at, offset)) = pin {
            self.place_line(at, x, offset);
        } else if next.starts_at_top() && (previous.is_none() || keep_top) {
            text.scrollRangeToVisible(NSRange::new(0, 0));
            self.view.scrollPoint(NSPoint::new(x, 0.));
        } else if previous.is_none() || follow {
            text.scrollRangeToVisible(NSRange::new(next.utf16_len(), 0));
            let bottom = self.view.bounds().size.height - self.view.visibleRect().size.height;
            self.view.scrollPoint(NSPoint::new(x, bottom.max(0.)));
        } else if let Some((at, offset)) = restore {
            text.scrollRangeToVisible(NSRange::new(at, 0));
            if next.reading_position().is_some() {
                self.place_line(at, x, offset);
            } else if let Some(y) = self.line_y(at) {
                self.view.scrollPoint(NSPoint::new(x, y - offset));
            }
        }
        if resize || !unchanged {
            if resize {
                flow::fit(&self.view);
            }
            snippets::set(&self.view, next, self.overlay);
        }
        self.reveal(next, style, !unchanged);
        if previous.is_none() && style.is_none_or(|s| s.search_match.is_none()) {
            self.restore_position(next, horizontal);
        }
        *shown = Some(next.clone());
        edited
    }
}
