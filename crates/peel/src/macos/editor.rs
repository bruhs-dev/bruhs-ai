use super::{send, style, Event};
use crate::{
    edit::{self, Command, CommandHandler},
    ControlStyle, Input, Key, TextStyle, Theme,
};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel, ClassType, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSColor, NSEvent, NSEventModifierFlags,
    NSLineBreakMode, NSMenu, NSText, NSTextDelegate, NSTextField, NSTextInputClient, NSTextView,
    NSTextViewDelegate, NSView,
};
use objc2_app_kit::{
    NSLayoutManagerDelegate, NSTextStorage, NSTextStorageDidProcessEditingNotification,
};
use objc2_foundation::NSNotificationCenter;
use objc2_foundation::{
    MainThreadMarker, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize,
    NSString, NSUndoManager,
};
use std::cell::Cell;

mod completion;
mod headers;
mod measure;
mod presentation;

define_class!(
    // SAFETY: AppKit handles rendering. Pointer events must reach the editor below.
    #[unsafe(super=NSTextField)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelEditorHint"]
    struct Hint;
    impl Hint {
        #[unsafe(method(peelStorageChanged:))]
        fn storage_changed(&self, notification: &NSNotification) {
            if let Some(storage) = notification.object().and_then(|o|o.downcast::<NSTextStorage>().ok()) {
                self.setHidden(storage.length() != 0);
            }
        }
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, _: NSPoint) -> Option<Retained<NSView>> { None }
    }
);

impl Hint {
    fn new(mtm: MainThreadMarker, view: &NSTextView, theme: Option<Theme>) -> Retained<Self> {
        // SAFETY: Hint has no ivars and inherits NSTextField's designated initializer.
        let hint: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(())), initWithFrame: NSRect::default()]
        };
        hint.setBezeled(false);
        hint.setBordered(false);
        hint.setDrawsBackground(false);
        hint.setEditable(false);
        hint.setSelectable(false);
        hint.setAccessibilityElement(false);
        hint.setUsesSingleLineMode(true);
        hint.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        hint.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        hint.setFont(view.font().as_deref());
        let color = theme
            .and_then(|t| t.secondary.foreground)
            .map_or_else(NSColor::placeholderTextColor, style::color);
        hint.setTextColor(Some(&color));
        // SAFETY: This editor owns its default AppKit text system on the main thread.
        let storage = unsafe { view.textStorage() }.expect("AppKit text storage");
        // SAFETY: The selector takes one notification. The observed storage belongs
        // to this main-thread editor and we unregister before releasing the hint.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &hint,
                sel!(peelStorageChanged:),
                Some(NSTextStorageDidProcessEditingNotification),
                Some(&storage),
            );
        }
        view.addSubview(&hint);
        hint
    }
}

define_class!(
    // SAFETY: This view uses the main-thread NSTextView factory and adds no instance storage.
    #[unsafe(super=NSTextView)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelEditorText"]
    struct EditorText;

    impl EditorText {
        #[unsafe(method(updateDragTypeRegistration))]
        fn update_drag_type_registration(&self) {
            if let Some(delegate) = self.delegate() {
                let object: &objc2::runtime::AnyObject = (*delegate).as_ref();
                if object
                    .downcast_ref::<Delegate>()
                    .is_some_and(|editor| editor.ivars().passes_drops.get())
                {
                    self.unregisterDraggedTypes();
                    return;
                }
            }
            // SAFETY: Forward AppKit's registration update to NSTextView outside file drop zones.
            unsafe { msg_send![super(self), updateDragTypeRegistration] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let marked = self.hasMarkedText();
            // SAFETY: Forward this main-thread responder callback to NSTextView.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned && !marked {
                if let Some(delegate) = self.delegate() {
                    let object: &objc2::runtime::AnyObject = (*delegate).as_ref();
                    if let Some(editor) = object.downcast_ref::<Delegate>() {
                        send(Event::Input(editor.ivars().key, Input::Blur));
                    }
                }
            }
            resigned
        }

        #[unsafe(method(drawViewBackgroundInRect:))]
        fn background(&self, rect: NSRect) {
            // SAFETY: Forward this NSTextView drawing callback to its superclass.
            unsafe { let _: () = msg_send![super(self), drawViewBackgroundInRect: rect]; }
            if let Some(delegate) = self.delegate() {
                let object: &objc2::runtime::AnyObject = (*delegate).as_ref();
                if let Some(editor) = object.downcast_ref::<Delegate>() {
                    editor.ivars().headers.draw();
                }
            }
        }

        #[unsafe(method(textContainerOrigin))]
        fn origin(&self) -> NSPoint {
            // SAFETY: Invoke the superclass implementation of the same NSTextView getter.
            let mut point: NSPoint = unsafe { msg_send![super(self), textContainerOrigin] };
            if let Some(delegate) = self.delegate() {
                let object: &objc2::runtime::AnyObject = (*delegate).as_ref();
                if let Some(editor) = object.downcast_ref::<Delegate>() {
                    point.y += editor.ivars().offset.get();
                }
            }
            point
        }
    }
);

pub(super) fn reveal_below(view: &NSView) -> u16 {
    let Some(delegate) = view
        .downcast_ref::<EditorText>()
        .and_then(|editor| editor.delegate())
    else {
        return 0;
    };
    let object: &objc2::runtime::AnyObject = (*delegate).as_ref();
    object
        .downcast_ref::<Delegate>()
        .map_or(0, |editor| editor.ivars().reveal_below.get())
}

struct State {
    completion: completion::Preview,
    offset: Cell<f64>,
    reveal_below: Cell<u16>,
    headers: headers::Headers,
    paint: Retained<presentation::LayoutDelegate>,
    key: Key,
    command: Cell<Option<CommandHandler>>,
    observe_cursor: Cell<bool>,
    passes_drops: Cell<bool>,
    undo: Retained<NSUndoManager>,
    view: Retained<NSTextView>,
}

define_class!(
    // SAFETY: AppKit owns all callbacks on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelEditorDelegate"]
    #[ivars=State]
    struct Delegate;

    // SAFETY: NSObject implements NSObjectProtocol.
    unsafe impl NSObjectProtocol for Delegate {}
    impl Delegate {
        #[unsafe(method(peelEditorHeader:))]
        fn header(&self, sender: &headers::Button) {
            self.ivars().headers.press(self, sender);
        }

        #[unsafe(method(peelHistoryChanged:))]
        fn history_changed(&self, _: &NSNotification) {
            self.commit_text();
        }
    }
    // SAFETY: Only attached to this editor's NSTextView.
    unsafe impl NSTextDelegate for Delegate {
        #[unsafe(method(textDidChange:))]
        fn changed(&self, _: &NSNotification) {
            let undo = &self.ivars().undo;
            if !undo.isUndoing() && !undo.isRedoing() {
                self.commit_text();
            }
        }
    }
    // SAFETY: The methods follow the protocol's main-thread signatures.
    unsafe impl NSTextViewDelegate for Delegate {
        #[unsafe(method(textViewDidChangeSelection:))]
        fn selected(&self, _: &NSNotification) {
            let state = self.ivars();
            state.completion.layout(&state.view);
            if state.observe_cursor.get() && !state.view.hasMarkedText(){
                send(Event::Input(state.key, Input::EditorCursor));
            }
            if state.paint.ivars().selection(&state.view) {
                state.headers.invalidate();
                send(Event::Input(state.key, Input::EditorReflow));
            }
        }
        #[unsafe(method_id(undoManagerForTextView:))]
        fn undo_manager(&self, _: &NSTextView) -> Option<Retained<NSUndoManager>> {
            Some(self.ivars().undo.clone())
        }

        #[unsafe(method_id(textView:menu:forEvent:atIndex:))]
        fn context_menu(
            &self,
            _: &NSTextView,
            menu: &NSMenu,
            _: &NSEvent,
            _: usize,
        ) -> Option<Retained<NSMenu>> {
            super::paste::retarget(menu);
            Some(objc2::Message::retain(menu))
        }

        #[unsafe(method(textView:doCommandBySelector:))]
        unsafe fn command(&self, editor: &NSTextView, selector: Sel) -> bool {
            (selector == sel!(insertTab:) && self.ivars().completion.accept(editor))
                || !editor.hasMarkedText()
                && self.ivars().command.get().is_some_and(|handler| {
                    apply(editor, selector, handler)
                        || (selector == sel!(insertNewline:)
                            && !NSEvent::modifierFlags_class()
                                .contains(NSEventModifierFlags::Shift)
                            && send(Event::Input(self.ivars().key, Input::Activate)))
                })
        }
    }
);

impl Delegate {
    fn commit_text(&self) {
        let state = self.ivars();
        state.paint.ivars().dirty.set(true);
        if !state.view.hasMarkedText() {
            send(Event::Input(
                state.key,
                Input::Edit(state.view.string().to_string()),
            ));
        }
    }

    fn observe_history(&self) {
        use objc2_foundation::{
            NSUndoManagerDidRedoChangeNotification, NSUndoManagerDidUndoChangeNotification,
        };
        // SAFETY: The selector takes a notification from this editor's undo manager on the main thread. Editor unregisters on drop.
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            for name in [
                NSUndoManagerDidUndoChangeNotification,
                NSUndoManagerDidRedoChangeNotification,
            ] {
                center.addObserver_selector_name_object(
                    self,
                    sel!(peelHistoryChanged:),
                    Some(name),
                    Some(&self.ivars().undo),
                );
            }
        }
    }
}

pub(super) fn selection(editor: &NSTextView) -> (String, std::ops::Range<usize>) {
    let text: &NSText = editor;
    let source = text.string().to_string();
    let selected = text.selectedRange();
    let bytes = |i| edit::from_utf16(&source, i);
    let selection =
        bytes(selected.location)..bytes(selected.location.saturating_add(selected.length));
    (source, selection)
}

pub(super) fn click(
    window: &objc2_app_kit::NSWindow,
    controls: &std::collections::HashMap<Key, super::Mounted>,
    event: &NSEvent,
) -> Option<(Key, Input)> {
    let modifiers = NSEventModifierFlags::Shift
        | NSEventModifierFlags::Control
        | NSEventModifierFlags::Option
        | NSEventModifierFlags::Command;
    if !window.isKeyWindow()
        || event.clickCount() != 1
        || event.modifierFlags().intersects(modifiers)
    {
        return None;
    }
    let root = window.contentView()?;
    let at = event.locationInWindow();
    // SAFETY: The attached content view and its parent stay alive during this main-thread hit test.
    let parent = unsafe { root.superview()? };
    let hit = root.hitTest(parent.convertPoint_fromView(at, None))?;
    let view = hit.downcast_ref::<NSTextView>()?;
    if !view.isEditable() || view.hasMarkedText() || view.string().length() == 0 {
        return None;
    }
    let editor = controls
        .values()
        .find_map(|control| match &control.widget {
            super::Widget::Editor(e) if std::ptr::eq(view, &*e.view) => Some(e),
            _ => None,
        })?;
    let state = editor.delegate.ivars();
    let handler = state.command.get()?;
    let local = view.convertPoint_fromView(at, None);
    let origin = view.textContainerOrigin();
    let point = NSPoint::new(local.x - origin.x, local.y - origin.y);
    // SAFETY: The live editor owns both layout objects on this main thread.
    let (layout, container) = unsafe { (view.layoutManager()?, view.textContainer()?) };
    let glyph = layout.glyphIndexForPoint_inTextContainer(point, &container);
    if glyph >= layout.numberOfGlyphs() {
        return None;
    }
    let rect = layout.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
    if point.x < rect.origin.x
        || point.x >= rect.origin.x + rect.size.width
        || point.y < rect.origin.y
        || point.y >= rect.origin.y + rect.size.height
    {
        return None;
    }
    let (source, selected) = selection(view);
    let byte = edit::from_utf16(&source, layout.characterIndexForGlyphAtIndex(glyph));
    let (change, next) = edit::resolve_command(handler, &source, selected, Command::Click(byte))?;
    if !window.makeFirstResponder(Some(view)) {
        return None;
    }
    editor.replace(&change, &next);
    if view.string().to_string() != next {
        return None;
    }
    let start = edit::to_utf16(&next, change.selection.start);
    let end = edit::to_utf16(&next, change.selection.end);
    view.setSelectedRange(NSRange::new(start, end - start));
    Some((state.key, Input::Edit(next)))
}

fn apply(editor: &NSTextView, selector: Sel, handler: CommandHandler) -> bool {
    let command = if selector == sel!(insertNewline:) {
        if NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift) {
            Command::ShiftEnter
        } else {
            Command::Enter
        }
    } else if selector == sel!(insertTab:) {
        Command::Tab
    } else if selector == sel!(insertBacktab:) {
        Command::ShiftTab
    } else {
        return false;
    };
    let text: &NSText = editor;
    let (source, selection) = selection(editor);
    let Some((change, next)) = edit::resolve_command(handler, &source, selection, command) else {
        return false;
    };
    let range = |s: &str, r: std::ops::Range<usize>| {
        let start = edit::to_utf16(s, r.start);
        NSRange::new(start, edit::to_utf16(s, r.end) - start)
    };
    let replacement = range(&source, change.range);
    // SAFETY: The replacement is an NSString and resolve_command checked both
    // byte ranges against this exact source and the resulting text.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(&change.text), replacement);
    }
    if text.string().to_string() == next {
        let selected = range(&next, change.selection);
        text.setSelectedRange(selected);
        text.scrollRangeToVisible(selected);
    }
    true
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Surface {
    line_height: Option<f64>,
    text: Option<TextStyle>,
    fill: Option<crate::Rgb>,
    caret: Option<crate::Rgb>,
    selection: Option<crate::Rgb>,
    placeholder: Option<crate::Rgb>,
    padding: Option<(u16, u16)>,
    bottom: Option<u16>,
    radius: u16,
    border: Option<crate::Rgb>,
}

pub(super) struct Editor {
    pub frame: Retained<NSView>,
    pub view: Retained<NSTextView>,
    hint: Retained<Hint>,
    delegate: Retained<Delegate>,
    pub id: Cell<Option<u64>>,
    default_text: TextStyle,
    default_fill: Option<crate::Rgb>,
    default_hint: Option<crate::Rgb>,
    surface: Cell<Surface>,
}

impl Editor {
    pub fn new(mtm: MainThreadMarker, key: Key, theme: Option<Theme>) -> Self {
        // SAFETY: The main-thread NSTextView factory constructs the receiving subclass and its scroll view.
        let scroll: Retained<objc2_app_kit::NSScrollView> =
            unsafe { msg_send![EditorText::class(), scrollableTextView] };
        let frame = NSView::new(mtm);
        scroll.setFrame(frame.bounds());
        scroll.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        frame.addSubview(&scroll);
        let view = scroll
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .expect("AppKit scrollable text view");
        let this = Delegate::alloc(mtm).set_ivars(State {
            completion: Default::default(),
            offset: Cell::new(0.),
            reveal_below: Cell::new(0),
            headers: Default::default(),
            paint: presentation::LayoutDelegate::new(),
            key,
            command: Cell::new(None),
            observe_cursor: Cell::new(false),
            passes_drops: Cell::new(false),
            undo: NSUndoManager::new(mtm),
            view: view.clone(),
        });
        // SAFETY: The initialized NSObject subclass is retained alongside the text view.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        delegate.observe_history();
        view.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        view.setRichText(false);
        view.setAllowsUndo(true);
        view.setAutomaticQuoteSubstitutionEnabled(false);
        view.setAutomaticDashSubstitutionEnabled(false);
        view.setAutomaticTextReplacementEnabled(false);
        view.setAutomaticSpellingCorrectionEnabled(false);
        view.setTextContainerInset(NSSize::new(10., 8.));
        if let Some(theme) = theme {
            view.setFont(Some(&style::font(theme.body)));
            if let Some(ink) = theme.body.foreground {
                view.setTextColor(Some(&style::color(ink)));
                view.setInsertionPointColor(Some(&style::color(ink)));
            }
        }
        let hint = Hint::new(mtm, &view, theme);
        Self {
            hint,
            frame,
            view,
            delegate,
            id: Cell::new(None),
            default_text: theme.map(|t| t.body).unwrap_or_default(),
            default_fill: theme.map(|t| t.surface),
            default_hint: theme.and_then(|t| t.secondary.foreground),
            surface: Cell::default(),
        }
    }

    pub(super) fn theme(&mut self, theme: Option<Theme>) {
        self.default_text = theme.map(|t| t.body).unwrap_or_default();
        self.default_fill = theme.map(|t| t.surface);
        self.default_hint = theme.and_then(|t| t.secondary.foreground);
    }

    fn style(&self, style: Option<&ControlStyle>) {
        let padding = style.and_then(|s| s.text_padding);
        let radius = style.map_or(0, |s| s.radius);
        let border = style.and_then(|s| s.border);
        let next = Surface {
            line_height: style
                .and_then(|s| s.line_height)
                .filter(|h| h.is_finite() && *h > 0.),
            text: Some({
                let mut text = style.map_or(self.default_text, |s| s.text);
                text.foreground = text.foreground.or(self.default_text.foreground);
                text
            }),
            fill: style.and_then(|s| s.fill).or(self.default_fill),
            caret: style.and_then(|s| s.caret),
            selection: style.and_then(|s| s.selection),
            placeholder: style.and_then(|s| s.placeholder).or(self.default_hint),
            padding,
            bottom: style.and_then(|s| s.editor_bottom_padding),
            radius,
            border,
        };
        let previous = self.surface.replace(next);
        if previous == next {
            return;
        }
        if previous.fill != next.fill {
            let color = next
                .fill
                .map_or_else(NSColor::textBackgroundColor, style::color);
            self.view.setBackgroundColor(&color);
            if let Some(scroll) = self.view.enclosingScrollView() {
                scroll.setBackgroundColor(&color);
            }
        }
        if previous.text != next.text {
            let text = next.text.unwrap_or(self.default_text);
            let font = style::font(text);
            self.view.setFont(Some(&font));
            self.hint.setFont(Some(&font));
            let ink = text
                .foreground
                .or(self.default_text.foreground)
                .map_or_else(NSColor::textColor, style::color);
            self.view.setTextColor(Some(&ink));
        }
        if previous.caret != next.caret || previous.text != next.text {
            let caret = next
                .caret
                .map(style::color)
                .or_else(|| self.view.textColor());
            self.view.setInsertionPointColor(caret.as_deref());
        }
        if previous.selection != next.selection || previous.text != next.text {
            if let (Some(fill), Some(ink)) = (next.selection, self.view.textColor()) {
                style::select_with(&self.view, fill, &ink);
            }
        }
        if previous.placeholder != next.placeholder {
            let ink = next
                .placeholder
                .map_or_else(NSColor::placeholderTextColor, style::color);
            self.hint.setTextColor(Some(&ink));
        }
        // SAFETY: The editor owns the text container and uses it on the UI thread.
        if let Some(container) = unsafe { self.view.textContainer() } {
            container.setLineFragmentPadding(if padding.is_some() { 0. } else { 5. });
        }
        let (x, y) = padding.unwrap_or((10, 8));
        let symmetric = (f64::from(y) + f64::from(next.bottom.unwrap_or(y))) * 0.5;
        self.delegate.ivars().offset.set(f64::from(y) - symmetric);
        self.view
            .setTextContainerInset(NSSize::new(x.into(), symmetric));
        self.view.invalidateTextContainerOrigin();
        if radius != 0 || border.is_some() {
            self.frame.setWantsLayer(true);
        }
        if let Some(layer) = self.frame.layer() {
            layer.setCornerRadius(radius.into());
            layer.setMasksToBounds(radius != 0);
            layer.setBorderWidth(if border.is_some() { 1. } else { 0. });
            if let Some(stroke) = border {
                layer.setBorderColor(Some(&style::color(stroke).CGColor()));
            }
        }
    }

    pub fn replace(&self, change: &edit::TextEdit, next: &str) {
        if self.view.hasMarkedText() {
            return;
        }
        let source = self.view.string().to_string();
        if source == next || !change.transforms(&source, next) {
            return;
        }
        let start = edit::to_utf16(&source, change.range.start);
        let end = edit::to_utf16(&source, change.range.end);
        self.view.breakUndoCoalescing();
        // SAFETY: The retained plain-text editor still contains the validated source.
        unsafe {
            self.view.insertText_replacementRange(
                &NSString::from_str(&change.text),
                NSRange::new(start, end - start),
            );
        }
        self.view.breakUndoCoalescing();
    }

    pub fn link_header_keys(&self) {
        self.delegate.ivars().headers.link_keys(&self.view);
    }

    pub fn observe_cursor(&self, enabled: bool) {
        self.delegate.ivars().observe_cursor.set(enabled);
    }

    pub fn pass_file_drops(&self, pass: bool) {
        let passed = self.delegate.ivars().passes_drops.replace(pass);
        if pass {
            if self.view.registeredDraggedTypes().count() > 0 {
                self.view.unregisterDraggedTypes();
            }
        } else if passed {
            self.view.updateDragTypeRegistration();
        }
    }

    pub fn sync(
        &self,
        name: &NSString,
        document_id: u64,
        value: &str,
        command: Option<CommandHandler>,
        style: Option<&ControlStyle>,
        presentation: Option<edit::Presentation>,
    ) {
        let previous = self.surface.get();
        self.style(style);
        self.delegate
            .ivars()
            .reveal_below
            .set(style.map_or(0, |value| value.editor_reveal_below));
        let description = style
            .and_then(|s| s.accessibility_label.as_deref())
            .filter(|s| !s.is_empty())
            .map(NSString::from_str);
        self.view
            .setAccessibilityLabel(Some(description.as_deref().unwrap_or(name)));
        let changed = self.id.replace(Some(document_id)) != Some(document_id)
            || previous != self.surface.get();
        self.delegate.ivars().command.set(command);
        if self.view.string().to_string() != value && !self.view.hasMarkedText() {
            self.delegate.ivars().paint.ivars().dirty.set(true);
            self.view.setString(&NSString::from_str(value));
            self.delegate.ivars().undo.removeAllActions();
            self.view
                .setSelectedRange(NSRange::new(value.encode_utf16().count(), 0));
        }
        self.delegate.ivars().paint.ivars().sync(
            &self.delegate,
            value,
            presentation,
            style,
            changed,
        );
        self.delegate.ivars().headers.layout(&self.view);
        self.hint.setStringValue(name);
        self.hint
            .setHidden(self.view.string().length() != 0 || self.view.hasMarkedText());
        let inset = self.view.textContainerOrigin();
        let left = if style.and_then(|s| s.text_padding).is_some() {
            inset.x - 2.
        } else {
            inset.x + 3.
        };
        let leading =
            self.surface
                .get()
                .line_height
                .zip(self.hint.font())
                .map_or(0., |(height, font)| {
                    ((height - font.ascender() + font.descender()) * 0.5)
                        .max(0.)
                        .round()
                });
        let top = inset.y + leading;
        let available = (self.view.bounds().size.height - top).max(0.);
        let wrap = available >= 36.;
        self.hint.setUsesSingleLineMode(!wrap);
        self.hint.setLineBreakMode(if wrap {
            NSLineBreakMode::ByWordWrapping
        } else {
            NSLineBreakMode::ByTruncatingTail
        });
        self.hint.setFrame(NSRect::new(
            NSPoint::new(left, top),
            NSSize::new(
                (self.view.bounds().size.width - 2. * left).max(0.),
                available.min(40.),
            ),
        ));
        self.delegate
            .ivars()
            .completion
            .sync(self, style.and_then(|s| s.editor_completion.as_deref()));
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        // SAFETY: Both observers belong to this main-thread editor and are still alive.
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            center.removeObserver(&self.hint);
            center.removeObserver(&self.delegate);
        }
        if self.delegate.ivars().paint.ivars().presented() {
            // SAFETY: The retained view still owns its layout manager until the editor is dropped.
            if let Some(layout) = unsafe { self.view.layoutManager() } {
                layout.setDelegate(None);
            }
        }
        self.view.setDelegate(None);
        self.delegate.ivars().undo.removeAllActions();
    }
}
