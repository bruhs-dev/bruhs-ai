use super::*;
use crate::edit::Header;
use objc2::AnyThread;
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSBezierPath, NSButton, NSLayoutManager};
use objc2_foundation::NSAttributedString;
use std::cell::RefCell;

pub(super) struct Title {
    header: Header,
    label: Retained<NSAttributedString>,
}

fn text(value: &str, style: TextStyle) -> Retained<NSAttributedString> {
    let attrs = super::super::apple_text::attributes(style);
    // SAFETY: The text attributes contain the AppKit values for their corresponding keys.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(value),
            Some(&attrs),
        )
    }
}

define_class!(
    // SAFETY: AppKit dispatches drawing and button actions on the main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelEditorHeader"]
    #[ivars = Title]
    pub(super) struct Button;
    impl Button {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            self.paint();
        }
    }
);

impl Button {
    fn paint(&self) {
        let title = self.ivars();
        let size = self.bounds().size;
        let ink = title
            .header
            .text
            .foreground
            .map_or_else(NSColor::labelColor, style::color);
        if self.isHighlighted() {
            ink.colorWithAlphaComponent(0.12).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), 6., 6.).fill();
        }
        let height = title.label.size().height;
        title.label.drawInRect(NSRect::new(
            NSPoint::new(7., ((size.height - height) * 0.5).round()),
            NSSize::new((size.width - LABEL_PADDING).max(0.), height.ceil()),
        ));
        let x = size.width - 11.;
        let y = size.height * 0.5;
        let arrow = NSBezierPath::bezierPath();
        arrow.moveToPoint(NSPoint::new(x - 3., y - 1.5));
        arrow.lineToPoint(NSPoint::new(x, y + 1.5));
        arrow.lineToPoint(NSPoint::new(x + 3., y - 1.5));
        arrow.setLineWidth(1.5);
        ink.setStroke();
        arrow.stroke();
    }
    fn new(delegate: &Delegate, header: &Header, index: usize) -> Retained<Self> {
        let label = text(&header.label, header.text);
        let object = Self::alloc(delegate.mtm()).set_ivars(Title {
            label,
            header: header.clone(),
        });
        // SAFETY: The button is initialized with its title state and targets its owning editor delegate.
        let button: Retained<Self> =
            unsafe { msg_send![super(object),initWithFrame:NSRect::default()] };
        let id = format!("{}-header-{index}", delegate.ivars().key);
        button.setBordered(false);
        button.setTitle(&NSString::from_str(&header.label));
        button.setAccessibilityIdentifier(Some(&NSString::from_str(&id)));
        button.setAccessibilityLabel(Some(&NSString::from_str(&header.accessible)));
        button.setToolTip(Some(&NSString::from_str(&header.accessible)));
        // SAFETY: The selector accepts this button as sender. AppKit keeps a weak target.
        unsafe {
            button.setTarget(Some(delegate));
            button.setAction(Some(sel!(peelEditorHeader:)));
        }
        button
    }

    fn width(&self) -> f64 {
        let title = self.ivars();
        title.label.size().width.ceil() + LABEL_PADDING
    }
}

const LABEL_PADDING: f64 = 30.;
const MARGIN: f64 = 6.;

fn width(view: &NSTextView) -> f64 {
    view.bounds().size.width - 2. * view.textContainerOrigin().x
}

pub(super) fn required_width(
    source: &str,
    header: &Header,
    body: TextStyle,
    layout: &edit::Layout,
) -> f64 {
    let line = &source[header.body.clone()];
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty()
        || line.len() > 8192
        || line.contains(['\n', '\r', '\t', '\u{2028}', '\u{2029}'])
    {
        return f64::INFINITY;
    }
    let indent = layout
        .indents
        .binary_search_by_key(&header.body.start, |i| i.start)
        .map_or(0., |i| layout.indents[i].first_line);
    let menu = text(&header.label, header.text).size().width.ceil() + LABEL_PADDING;
    indent + text(line, body).size().width.ceil() + 3. * MARGIN + menu
}

struct Entry {
    button: Retained<Button>,
    first: usize,
    last: usize,
    panel: NSRect,
    required: f64,
    trailing: bool,
    bottom: f64,
}

#[derive(Default)]
pub(super) struct Headers {
    entries: RefCell<Vec<Entry>>,
    width: Cell<f64>,
}

fn line(layout: &NSLayoutManager, at: usize) -> Option<NSRect> {
    let glyph = layout.glyphIndexForCharacterAtIndex(at);
    if glyph >= layout.numberOfGlyphs() {
        return None;
    }
    // SAFETY: The glyph belongs to this layout manager and the optional output range is unused.
    Some(unsafe {
        layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
    })
}

pub(super) fn ranges<'a>(
    value: &'a str,
    headers: &'a [Header],
) -> impl Iterator<Item = (&'a Header, usize, usize)> {
    let mut from = 0;
    let mut units = 0;
    headers.iter().filter_map(move |header| {
        let gap = value.get(from..header.start)?;
        let title = value.get(header.start..header.body.start)?;
        if !title.ends_with('\n') {
            return None;
        }
        value.get(header.body.clone())?;
        let block = value.get(header.start..header.body.end)?;
        let first = units + gap.encode_utf16().count();
        units = first + block.encode_utf16().count();
        from = header.body.end;
        Some((header, first, units - 1))
    })
}

impl Headers {
    pub(super) fn needs_reflow(&self, view: &NSTextView) -> bool {
        let entries = self.entries.borrow();
        if entries.is_empty() {
            return false;
        }
        let room = width(view);
        entries.iter().any(|e| e.trailing != (room >= e.required))
    }

    pub(super) fn heights(&self, mut apply: impl FnMut(usize, f64, f64)) {
        for entry in self.entries.borrow().iter() {
            apply(
                entry.first,
                if entry.trailing { 1. } else { 2. },
                entry.bottom,
            );
        }
    }

    pub(super) fn sync(
        &self,
        delegate: &Delegate,
        value: &str,
        runs: &edit::Layout,
        body: TextStyle,
        line: Option<f64>,
    ) {
        let headers = &runs.headers;
        let view = &delegate.ivars().view;
        let mut entries = self.entries.borrow_mut();
        if entries.is_empty() && headers.is_empty() {
            return;
        }
        let room = width(view);
        let mut count = 0;
        for (header, first, last) in ranges(value, headers) {
            let required = if line.is_some() {
                required_width(value, header, body, runs)
            } else {
                f64::INFINITY
            };
            let trailing = room >= required;
            let bottom = if header.body.is_empty() {
                0.
            } else {
                line.unwrap_or_default() * 0.5
            };
            if let Some(old) = entries.get_mut(count).filter(|e| {
                let old = &e.button.ivars().header;
                old.start == header.start
                    && old.label == header.label
                    && old.accessible == header.accessible
                    && old.text == header.text
                    && old.background == header.background
            }) {
                old.first = first;
                old.last = last;
                old.required = required;
                old.trailing = trailing;
                old.bottom = bottom;
            } else {
                let button = Button::new(delegate, header, count);
                view.addSubview(&button);
                let entry = Entry {
                    button,
                    first,
                    last,
                    panel: NSRect::default(),
                    required,
                    trailing,
                    bottom,
                };
                if count < entries.len() {
                    entries[count].button.removeFromSuperview();
                    entries[count] = entry;
                } else {
                    entries.push(entry);
                }
            }
            count += 1;
        }
        for e in entries.drain(count..) {
            e.button.removeFromSuperview();
        }
        self.width.set(0.);
        view.setNeedsDisplay(true);
    }

    pub(super) fn layout(&self, view: &NSTextView) {
        if self.entries.borrow().is_empty() || view.hasMarkedText() {
            return;
        }
        let origin = view.textContainerOrigin();
        let width = view.bounds().size.width - 2. * origin.x;
        if width <= 0. || self.width.replace(width) == width {
            return;
        }
        // SAFETY: The editor owns the layout manager for this synchronous layout pass.
        let Some(layout) = (unsafe { view.layoutManager() }) else {
            return;
        };
        let len = view.string().length();
        for e in self.entries.borrow_mut().iter_mut() {
            if e.last >= len {
                continue;
            }
            let (Some(first), Some(last)) = (line(&layout, e.first), line(&layout, e.last)) else {
                continue;
            };
            let y = origin.y + first.origin.y;
            e.panel = NSRect::new(
                NSPoint::new(origin.x, y),
                NSSize::new(width, last.origin.y + last.size.height - first.origin.y),
            );
            let button_width = e.button.width().min((width - 2. * MARGIN).max(0.));
            let (x, height) = if e.trailing {
                (
                    origin.x + width - button_width - MARGIN,
                    e.panel.size.height,
                )
            } else {
                (origin.x + MARGIN, first.size.height)
            };
            let button_height = height.min(30.);
            e.button.setFrame(NSRect::new(
                NSPoint::new(x, y + (height - button_height) * 0.5),
                NSSize::new(button_width, button_height),
            ));
        }
    }

    pub(super) fn invalidate(&self) {
        self.width.set(0.);
    }

    pub(super) fn link_keys(&self, view: &NSTextView) {
        let entries = self.entries.borrow();
        if entries.is_empty() {
            return;
        }
        // SAFETY: The host retained the following view and the editor owns each mounted header.
        unsafe {
            let next = view.nextKeyView();
            let mut previous: &NSView = view;
            for entry in &*entries {
                previous.setNextKeyView(Some(&entry.button));
                previous = &entry.button;
            }
            previous.setNextKeyView(next.as_deref());
        }
    }

    pub(super) fn draw(&self) {
        if let Ok(entries) = self.entries.try_borrow() {
            for e in &*entries {
                style::color(e.button.ivars().header.background).setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(e.panel, 8., 8.).fill();
            }
        }
    }

    pub(super) fn press(&self, delegate: &Delegate, sender: &Button) {
        let state = delegate.ivars();
        if state.view.hasMarkedText()
            || !self
                .entries
                .borrow()
                .iter()
                .any(|e| std::ptr::eq(&*e.button, sender))
        {
            return;
        }
        let Some(content) = state.view.window().and_then(|w| w.contentView()) else {
            return;
        };
        let rect = sender.convertRect_toView(sender.bounds(), Some(&content));
        let top = content.bounds().size.height - rect.origin.y - rect.size.height;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "The anchor rounds window coordinates to whole logical points"
        )]
        let anchor =
            [rect.origin.x, top, rect.size.width, rect.size.height].map(|v| v.round() as i32);
        send(Event::Input(
            state.key,
            Input::EditorHeader(Some(sender.ivars().header.start), Some(anchor)),
        ));
    }
}
