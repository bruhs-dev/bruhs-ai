use super::*;
use crate::{Snippet, TextStyle};
use objc2::{sel, AnyThread, DefinedClass};
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSBezierPath, NSPasteboard};
use objc2_foundation::{NSAttributedString, NSObjectNSDelayedPerforming};
use std::time::{Duration, Instant};

mod fit;
pub(in crate::macos) use fit::fit_snippets;
pub(super) use fit::reserved;

const WRAP_WIDTH: f64 = 62.;

struct Headers {
    view: usize,
    text: TextSnapshot,
    bars: flow::Bars,
    buttons: Vec<(usize, Retained<CopyButton>)>,
}

thread_local! {
    static HEADERS: RefCell<Vec<Headers>> = const {RefCell::new(Vec::new())};
}

struct Header {
    content: RefCell<Content>,
    language: Retained<NSAttributedString>,
    toggle: Retained<NSButton>,
    caption: std::cell::OnceCell<Retained<objc2_app_kit::NSTextField>>,
    wrapped: Cell<Option<bool>>,
    until: Cell<Option<Instant>>,
    #[cfg(feature = "test-support")]
    board: RefCell<Option<Retained<NSPasteboard>>>,
}

define_class!(
    // SAFETY: AppKit creates and calls the document buttons on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelSnippetCopy"]
    #[ivars=Header]
    struct CopyButton;
    impl CopyButton {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            self.paint();
        }

        #[unsafe(method(peelToggleWrap:))]
        fn toggle(&self, _: &NSButton) {
            // SAFETY: The button is mounted directly on the owning document view.
            let Some(parent) = (unsafe { self.superview() }) else { return };
            if let Some(view) = parent.downcast_ref::<NSTextView>() {
                let block = self.ivars().content.borrow().block.clone();
                flow::toggle(view, &block);
            }
        }

        #[unsafe(method(peelCopySnippet:))]
        fn activate(&self, _: Option<&objc2::runtime::AnyObject>) {
            // SAFETY: The retained parent is queried synchronously on the AppKit thread.
            let Some(parent) = (unsafe { self.superview() }) else { return };
            let Some(view) = parent.downcast_ref::<NSTextView>() else { return };
            let range = self.ivars().content.borrow().block.utf16.clone();
            let text = view.string();
            if range.end > text.length() || range.is_empty() { return; }
            let source = text.substringWithRange(NSRange::new(range.start,range.len()));
            #[cfg(feature = "test-support")]
            let board = self.ivars().board.borrow().clone().unwrap_or_else(NSPasteboard::generalPasteboard);
            #[cfg(not(feature = "test-support"))]
            let board = NSPasteboard::generalPasteboard();
            if super::super::transfer::copy_text(&board, &source.to_string()) {
                let delay = Duration::from_millis(1500);
                self.ivars().until.set(Some(Instant::now() + delay));
                self.update_label();
                // SAFETY: The run loop retains this button and the reset selector accepts nil.
                unsafe {
                    self.performSelector_withObject_afterDelay(sel!(peelResetCopy:), None, delay.as_secs_f64());
                }
            }
        }

        #[cfg(feature = "test-support")]
        #[unsafe(method(peelUseTestBoard:))]
        fn use_board(&self, board: &NSPasteboard) {
            use objc2::Message;
            self.ivars().board.replace(Some(board.retain()));
        }

        #[unsafe(method(peelResetCopy:))]
        fn reset(&self, _: Option<&objc2::runtime::AnyObject>) {
            if self.ivars().until.get().is_some_and(|end| Instant::now() >= end) {
                self.ivars().until.set(None);
                self.update_label();
            }
        }
    }
);

fn title(value: &str, style: TextStyle) -> Retained<NSAttributedString> {
    let attrs = apple_text::attributes(style);
    // SAFETY: The text attributes contain the AppKit values for their corresponding keys.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(value),
            Some(&attrs),
        )
    }
}

struct Content {
    block: Snippet,
    copy_width: f64,
    copy: Retained<NSAttributedString>,
    copied: Retained<NSAttributedString>,
}

impl Content {
    fn row_width(&self, language: &NSAttributedString) -> f64 {
        self.copy_width + WRAP_WIDTH + language.size().width.ceil() + 18.
    }

    fn new(block: Snippet) -> Self {
        let style = block.style;
        let copy = title(if block.partial { "Copy so far" } else { "Copy" }, style);
        let copied = title(
            if block.partial {
                "Copied so far"
            } else {
                "Copied"
            },
            style,
        );
        Self {
            copy_width: (copy.size().width.ceil() + 30.)
                .max(copied.size().width.ceil() + 12.)
                .max(68.),
            copy,
            copied,
            block,
        }
    }
}

impl CopyButton {
    fn create(view: &NSTextView, block: Snippet, index: usize) -> Retained<Self> {
        let style = block.style;
        let object = Self::alloc(view.mtm()).set_ivars(Header {
            language: title(block.label, style),
            toggle: NSButton::new(view.mtm()),
            caption: std::cell::OnceCell::new(),
            wrapped: Cell::new(None),
            content: RefCell::new(Content::new(block)),
            until: Cell::new(None),
            #[cfg(feature = "test-support")]
            board: RefCell::default(),
        });
        // SAFETY: The button has initialized ivars and the selector accepts its sender.
        let button: Retained<Self> =
            unsafe { msg_send![super(object), initWithFrame:NSRect::default()] };
        button.setBordered(false);
        button.setAccessibilityIdentifier(Some(&NSString::from_str(&format!(
            "copy-snippet-{index}"
        ))));
        button.update_label();
        // SAFETY: NSControl holds a weak target. The action takes this button as sender.
        unsafe {
            button.setTarget(Some(&button));
            button.setAction(Some(sel!(peelCopySnippet:)));
        }
        let toggle = &button.ivars().toggle;
        toggle.setBordered(false);
        toggle.setAccessibilityIdentifier(Some(&NSString::from_str(&format!(
            "wrap-snippet-{index}"
        ))));
        // SAFETY: The target outlives its sibling button and the selector accepts the button sender.
        unsafe {
            toggle.setTarget(Some(&button));
            toggle.setAction(Some(sel!(peelToggleWrap:)));
        }
        view.addSubview(&button);
        view.addSubview(toggle);
        button
    }

    fn update(&self, block: &Snippet) {
        let header = self.ivars();
        let mut content = header.content.borrow_mut();
        if content.block == *block {
            return;
        }
        let relabel = content.block.partial != block.partial;
        if relabel {
            *content = Content::new(block.clone());
        } else {
            content.block = block.clone();
        }
        drop(content);
        if header.until.take().is_some() || relabel {
            self.update_label();
        }
    }

    fn detach(&self) {
        if let Some(caption) = self.ivars().caption.get() {
            caption.removeFromSuperview();
        }
        self.ivars().toggle.removeFromSuperview();
        self.removeFromSuperview();
    }

    fn place_toggle(&self, view: &NSTextView, block: &Snippet, frame: NSRect) {
        let header = self.ivars();
        let button = &header.toggle;
        let wrap = flow::wrapped(view, block);
        if header.wrapped.replace(Some(wrap)) != Some(wrap) {
            let label = if wrap { "Unwrap" } else { "Wrap" };
            let name = if block.label == "Code" {
                NSString::from_str(&format!("{label} code"))
            } else {
                NSString::from_str(&format!("{label} {} code", block.label))
            };
            button.setAttributedTitle(&title(label, block.style));
            button.setAccessibilityLabel(Some(&name));
            if let Some(cell) = button.cell() {
                cell.setAccessibilityLabel(Some(&name));
            }
            button.setToolTip(Some(&name));
        }
        let width = WRAP_WIDTH;
        let right = frame.origin.x + frame.size.width - header.content.borrow().copy_width;
        let visible = right - frame.origin.x >= width;
        if button.isHidden() == visible {
            button.setHidden(!visible)
        }
        let rect = NSRect::new(
            NSPoint::new(right - width, frame.origin.y),
            NSSize::new(width, frame.size.height),
        );
        if visible && button.frame() != rect {
            button.setFrame(rect);
        }
    }

    fn update_label(&self) {
        let block = self.ivars().content.borrow().block.clone();
        let label = block.label;
        let verb = if self.ivars().until.get().is_some() {
            "Copied"
        } else {
            "Copy"
        };
        let mut name = if label == "Code" {
            format!("{verb} code")
        } else {
            format!("{verb} {label} code")
        };
        if block.partial {
            name.push_str(" so far");
        }
        let name = NSString::from_str(&name);
        self.setTitle(&name);
        self.setAccessibilityLabel(Some(&name));
        if let Some(cell) = self.cell() {
            cell.setAccessibilityLabel(Some(&name));
        }
        self.setToolTip(Some(&name));
        objc2_app_kit::NSView::setNeedsDisplay(self, true);
    }

    fn paint(&self) {
        let header = self.ivars();
        let content = header.content.borrow();
        let action = if header.until.get().is_some() {
            &content.copied
        } else {
            &content.copy
        };
        let size = self.bounds().size;
        let width = action.size().width.ceil();
        let x = (size.width - width - 6.).max(0.);
        let height = action.size().height.ceil();
        let y = ((size.height - height) * 0.5).round();
        if self.isHighlighted() {
            if let Some(ink) = content.block.style.foreground {
                color(ink).colorWithAlphaComponent(0.12).setFill();
                let highlight = NSRect::new(
                    NSPoint::new(x - 22., 2.),
                    NSSize::new(width + 28., size.height - 4.),
                );
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(highlight, 6., 6.).fill();
            }
        }
        action.drawInRect(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
        if x > 18. && header.until.get().is_none() {
            if let Some(ink) = content.block.style.foreground {
                color(ink).setStroke();
                let top = ((size.height - 12.) * 0.5).round();
                let paper = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    NSRect::new(NSPoint::new(x - 14.5, top + 3.5), NSSize::new(8., 8.)),
                    1.5,
                    1.5,
                );
                paper.setLineWidth(1.);
                paper.stroke();
                let back = NSBezierPath::bezierPath();
                back.moveToPoint(NSPoint::new(x - 17.5, top + 8.5));
                back.lineToPoint(NSPoint::new(x - 17.5, top + 0.5));
                back.lineToPoint(NSPoint::new(x - 9.5, top + 0.5));
                back.setLineWidth(1.);
                back.stroke();
            }
        }
        if size.width > header.language.size().width + content.copy_width + WRAP_WIDTH + 14. {
            header.language.drawInRect(NSRect::new(
                NSPoint::new(6., y),
                NSSize::new(x - 16., height),
            ));
        }
    }
}

pub(super) fn accessible_cell(
    view: &objc2_app_kit::NSView,
) -> Option<Retained<objc2::runtime::AnyObject>> {
    let button = view.downcast_ref::<NSButton>()?;
    if button.isHidden() || button.target()?.downcast_ref::<CopyButton>().is_none() {
        return None;
    }
    let cell = button.cell()?;
    cell.isAccessibilityElement()
        .then(|| Retained::into_super(Retained::into_super(cell)))
}

pub(super) fn forget(view: &NSTextView) {
    let key = std::ptr::from_ref(view).addr();
    let _ = HEADERS.try_with(|all| {
        let mut all = all.borrow_mut();
        if let Some(i) = all.iter().position(|row| row.view == key) {
            for (_, button) in all.swap_remove(i).buttons {
                button.detach();
            }
        }
    });
}

pub(super) fn set(view: &NSTextView, next: &TextSnapshot, style: Option<crate::ScrollbarStyle>) {
    if !next.has_snippets() {
        forget(view);
        return;
    }
    let key = std::ptr::from_ref(view).addr();
    HEADERS.with_borrow_mut(|all| {
        if let Some(row) = all.iter_mut().find(|row| row.view == key) {
            if !next.same_document(&row.text) {
                for (_, old) in row.buttons.drain(..) {
                    old.detach();
                }
            }
            if next.appended_since(&row.text).is_none() {
                row.bars.reset();
            }
            row.bars.update_style(style);
            row.text = next.clone();
        } else {
            all.push(Headers {
                view: key,
                text: next.clone(),
                buttons: Vec::new(),
                bars: flow::Bars::new(style),
            });
        }
    });
    place(view);
}

fn same_header(current: &Snippet, next: &Snippet) -> bool {
    current.utf16.start == next.utf16.start
        && current.label == next.label
        && current.style == next.style
}

pub(super) fn place(view: &NSTextView) {
    let _ = HEADERS.try_with(|all| {
        let Ok(mut all) = all.try_borrow_mut() else {
            return;
        };
        let key = std::ptr::from_ref(view).addr();
        let Some(row) = all.iter_mut().find(|row| row.view == key) else {
            return;
        };
        // SAFETY: The displayed view owns both layout objects.
        let (Some(layout), Some(container)) =
            (unsafe { (view.layoutManager(), view.textContainer()) })
        else {
            return;
        };
        let origin = view.textContainerOrigin();
        let mut local = view.visibleRect();
        local.origin.x -= origin.x;
        local.origin.y -= origin.y;
        let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(local, &container);
        // SAFETY: These glyphs belong to this container. The output pointer is optional.
        let visible = unsafe {
            layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
        };
        row.bars.place(view, &row.text, visible);
        let mut count = 0;
        let buttons = &mut row.buttons;
        row.text.visit_snippets(
            visible.location..visible.location.saturating_add(visible.length),
            |index, block| {
                if let Some(i) = buttons[count..].iter().position(|(id, b)| {
                    *id == index && same_header(&b.ivars().content.borrow().block, &block)
                }) {
                    buttons.swap(count, count + i);
                    buttons[count].1.update(&block);
                } else {
                    let button = CopyButton::create(view, block.clone(), index);
                    buttons.insert(count, (index, button));
                }
                let button = &buttons[count].1;
                count += 1;
                let glyph = layout.glyphIndexForCharacterAtIndex(block.utf16.start);
                // SAFETY: The first character belongs to the visible range.
                let line = unsafe {
                    layout
                        .lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
                };
                let left = f64::from(block.inset);
                let right = f64::from(block.end_inset);
                let width = (container.size().width - left - right).max(0.);
                let frame = NSRect::new(
                    NSPoint::new(origin.x + left, origin.y + line.origin.y),
                    NSSize::new(width, f64::from(Snippet::HEADER_HEIGHT)),
                );
                let frame = fit::toolbar(view, button, &block, frame, line.size.height);
                if button.frame() != frame {
                    button.setFrame(frame);
                }
            },
        );
        for (_, old) in buttons.drain(count..) {
            old.detach();
        }
    });
}

#[cfg(test)]
mod tests;
