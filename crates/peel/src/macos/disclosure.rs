use super::{rows::SCROLLER_INSET, send, style, Event, Target};
use crate::{DisclosureStyle, Input, Item, Key};
use objc2::{rc::Retained, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{ns_string, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;

const LABEL: usize = 0;
const ICON: usize = 1;
const LEADING: usize = 2;
const NOTE: usize = 3;
const LABEL_INSET: f64 = 2.;

pub(super) struct State {
    id: Cell<u64>,
    key: Key,
    rule: Cell<(NSRect, crate::Rgb)>,
}

objc2::define_class!(
    // SAFETY: A plain NSView that draws its rule on the main thread and
    // forwards VoiceOver's press to the list as a header activation.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelDisclosureCell"]
    #[ivars=State]
    pub(super) struct Header;

    impl Header {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _dirty: NSRect) {
            let (rect, ink) = self.ivars().rule.get();
            if rect.size.width > 0. {
                style::color(ink).setFill();
                NSRectFill(rect);
            }
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let state = self.ivars();
            send(Event::Input(state.key, Input::Open(state.id.get())))
        }
    }
);

fn header_box(style: DisclosureStyle, width: f64, height: f64, spacing: f64) -> NSRect {
    let box_height = f64::from(style.height);
    let y = (height - (f64::from(style.top) - spacing / 2.) - box_height).max(0.);
    NSRect::new(
        NSPoint::new(0., y),
        NSSize::new((width - SCROLLER_INSET).max(0.), box_height),
    )
}

/// The label and the note of a section header.
fn header_label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::new(), mtm);
    // Single-line mode lowers a font that leaves space between lines.
    label.setMaximumNumberOfLines(1);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setAccessibilityElement(false);
    label
}

/// Top of a label whose line of `font` sits in the middle of `frame`.
fn label_top(font: &NSFont, frame: NSRect, scale: f64) -> f64 {
    // A label draws its first baseline this far below its top.
    let ascent = font.ascender().round();
    let baseline = style::centered_baseline(font, frame.size.height, scale);
    frame.origin.y + frame.size.height - baseline + ascent
}

pub(super) fn stroke_ring(style: DisclosureStyle, bounds: NSRect) {
    let rect = NSRect::new(
        NSPoint::new(0.5, f64::from(style.top) + 0.5),
        NSSize::new(
            (bounds.size.width - SCROLLER_INSET - 1.).max(0.),
            (f64::from(style.height) - 1.).max(0.),
        ),
    );
    style::color(style.ring).setStroke();
    let path = NSBezierPath::bezierPathWithRect(rect);
    path.setLineWidth(1.);
    path.stroke();
}

impl Target {
    pub(super) fn disclosure_cell(
        &self,
        table: &NSTableView,
        item: &Item,
        style: DisclosureStyle,
        hovered: bool,
    ) -> Retained<NSView> {
        let id = ns_string!("PeelDisclosureCell");
        // SAFETY: Called from the table delegate on the main thread; a nil owner is allowed and the reused view is type-checked by downcast.
        let reused = unsafe { table.makeViewWithIdentifier_owner(id, None) };
        let cell = match reused.and_then(|view| view.downcast::<Header>().ok()) {
            Some(cell) => cell,
            None => {
                let cell = Header::alloc(self.mtm()).set_ivars(State {
                    id: Cell::new(item.id),
                    key: self.ivars().key,
                    rule: Cell::new((NSRect::default(), crate::Rgb(0, 0, 0))),
                });
                // SAFETY: Header inherits NSView's designated initializer.
                let cell: Retained<Header> =
                    unsafe { objc2::msg_send![super(cell), initWithFrame: NSRect::default()] };
                cell.setIdentifier(Some(id));
                let label = header_label(self.mtm());
                cell.addSubview(&label);
                let image = NSImageView::new(self.mtm());
                image.setAccessibilityElement(false);
                cell.addSubview(&image);
                let leading = NSImageView::new(self.mtm());
                leading.setAccessibilityElement(false);
                cell.addSubview(&leading);
                let note = header_label(self.mtm());
                cell.addSubview(&note);
                cell.setAccessibilityElement(true);
                // SAFETY: AppKit declares this process-lifetime accessibility role.
                cell.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
                cell
            }
        };
        cell.ivars().id.set(item.id);
        let open = item.disclosure.unwrap_or(false);
        let width = table.tableColumns().objectAtIndex(0).width();
        let height = f64::from(style.row_height()) - table.intercellSpacing().height;
        cell.setFrameSize(NSSize::new(width, height));
        let frame = header_box(style, width, height, table.intercellSpacing().height);
        let inset = 1. + f64::from(style.inset);
        let gap = f64::from(style.gap);
        let views = cell.subviews();
        let label = views
            .objectAtIndex(LABEL)
            .downcast::<NSTextField>()
            .expect("header label");
        let font = style::font(style.label);
        label.setFont(Some(&font));
        let ink = if hovered {
            Some(style.hover)
        } else {
            style.label.foreground
        };
        if let Some(ink) = ink {
            label.setTextColor(Some(&style::color(ink)));
        }
        label.setStringValue(&NSString::from_str(&item.label));
        let natural = label.cell().map_or(0., |cell| cell.cellSize().width.ceil());
        let icon = f64::from(style.icon_size);
        let icon_x = frame.origin.x + frame.size.width - inset - icon;
        let line = 20_f64.min(frame.size.height);
        let middle = frame.origin.y + frame.size.height / 2.;
        let label_top = label_top(&font, frame, style::scale(table));
        let leading = views
            .objectAtIndex(LEADING)
            .downcast::<NSImageView>()
            .expect("header mark");
        let mark = item.detail_mark.as_ref().map(style::mark).or_else(|| {
            item.detail_icon
                .and_then(|icon| style::template(icon.bytes))
        });
        leading.setImage(mark.as_deref());
        leading.setHidden(mark.is_none());
        leading.setContentTintColor(
            item.detail_mark
                .is_none()
                .then(|| style::color(style.icon_ink))
                .as_deref(),
        );
        let left = frame.origin.x + inset;
        leading.setFrame(NSRect::new(
            NSPoint::new(left, middle - icon / 2.),
            NSSize::new(icon, icon),
        ));
        let x = left + if mark.is_some() { icon + gap } else { 0. };
        let note = views
            .objectAtIndex(NOTE)
            .downcast::<NSTextField>()
            .expect("header note");
        note.setHidden(item.trailing.is_none());
        note.setFont(Some(&font));
        note.setTextColor(Some(&style::color(style.icon_ink)));
        note.setStringValue(&NSString::from_str(item.trailing.as_deref().unwrap_or("")));
        let end = icon_x - gap;
        let note_width = if item.trailing.is_some() {
            note.cell()
                .map_or(0., |cell| cell.cellSize().width.ceil())
                .min((end - x).max(0.))
        } else {
            0.
        };
        note.setFrame(NSRect::new(
            NSPoint::new(end - note_width, label_top - line),
            NSSize::new(note_width, line),
        ));
        let room = (end
            - x
            - if note_width > 0. {
                note_width + gap
            } else {
                0.
            })
        .max(0.);
        let label_width = natural.min(room + 2. * LABEL_INSET);
        label.setFrame(NSRect::new(
            NSPoint::new(x - LABEL_INSET, label_top - line),
            NSSize::new(label_width, line),
        ));
        let image = views
            .objectAtIndex(ICON)
            .downcast::<NSImageView>()
            .expect("header icon");
        image.setFrameCenterRotation(0.);
        image.setImage(style::template(style.icon).as_deref());
        image.setContentTintColor(Some(&style::color(style.icon_ink)));
        image.setFrame(NSRect::new(
            NSPoint::new(icon_x, middle - icon / 2.),
            NSSize::new(icon, icon),
        ));
        image.setFrameCenterRotation(match (mark.is_some(), open) {
            (true, false) => 90.,
            (false, true) => 180.,
            _ => 0.,
        });
        let start = if item.trailing.is_some() {
            end
        } else {
            x + label_width - 2. * LABEL_INSET + gap
        };
        let rule = NSRect::new(
            NSPoint::new(start, middle - 0.5),
            NSSize::new((end - start).max(0.), 1.),
        );
        cell.ivars().rule.set((rule, style.rule));
        cell.setNeedsDisplay(true);
        cell.setAccessibilityLabel(Some(&NSString::from_str(&item.title_with_note())));
        cell.setAccessibilityExpanded(open);
        cell.into_super()
    }
}

#[cfg(test)]
mod tests;
