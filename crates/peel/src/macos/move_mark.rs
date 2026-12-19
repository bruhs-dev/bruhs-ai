use super::mounted::Widget;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSColor, NSView};
use objc2_foundation::{ns_string, NSPoint, NSRect, NSSize};

const LINE: f64 = 2.;
const INSET: f64 = 8.;

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_move_mark(&mut self) {
        let mark = self.ui.row_move_spot().and_then(|(key, spot)| {
            let control = self.mounted.get(key)?;
            let Widget::List(_, table) = &control.widget else {
                return None;
            };
            let rows = control.target.ivars().rows.borrow();
            let index = rows.position(spot.id)?;
            let header = rows.disclosure_at(index).is_some();
            let accent = rows
                .check_style
                .map(|style| style.selected)
                .or(self.theme.map(|theme| theme.selection))?;
            let rect = table.rectOfRow(isize::try_from(index).ok()?);
            Some((key, table.clone(), rect, header, spot.after, accent))
        });
        let Some((key, table, rect, header, after, accent)) = mark else {
            if let Some((_, view)) = self.move_mark.take() {
                view.removeFromSuperview();
            }
            return;
        };
        if self
            .move_mark
            .as_ref()
            .is_some_and(|(list, _)| *list != key)
        {
            if let Some((_, view)) = self.move_mark.take() {
                view.removeFromSuperview();
            }
        }
        let (_, view) = self.move_mark.get_or_insert_with(|| {
            let view = NSView::new(table.mtm());
            view.setAccessibilityIdentifier(Some(ns_string!("peel-row-move-mark")));
            view.setAccessibilityElement(false);
            view.setWantsLayer(true);
            table.addSubview(&view);
            (key, view)
        });
        let ink = super::style::color(accent);
        let width = (rect.size.width - 2. * INSET).max(0.);
        let frame = if header {
            NSRect::new(
                NSPoint::new(rect.origin.x + INSET, rect.origin.y + 1.),
                NSSize::new(width, (rect.size.height - 2.).max(0.)),
            )
        } else {
            let edge = rect.origin.y + if after { rect.size.height } else { 0. };
            NSRect::new(
                NSPoint::new(rect.origin.x + INSET, edge - LINE / 2.),
                NSSize::new(width, LINE),
            )
        };
        view.setFrame(frame);
        if let Some(layer) = view.layer() {
            let clear = NSColor::clearColor();
            layer.setCornerRadius(if header { 6. } else { 1. });
            layer.setBackgroundColor(Some(&if header { &clear } else { &ink }.CGColor()));
            layer.setBorderColor(Some(&ink.CGColor()));
            layer.setBorderWidth(if header { 1. } else { 0. });
        }
    }
}
