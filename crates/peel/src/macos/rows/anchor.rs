use super::super::{send, Event, Input, Target};
use crate::Rows;
use objc2::DefinedClass;
use objc2_app_kit::NSTableView;

pub(in crate::macos) struct Anchor {
    id: u64,
    position: isize,
    offset: f64,
    added: usize,
}

impl Target {
    pub(in crate::macos) fn row_anchor(&self, table: &NSTableView, rows: &Rows) -> Option<Anchor> {
        let previous = self.ivars().rows.borrow();
        let view = table.visibleRect();
        let (top, bottom) = (view.origin.y, view.origin.y + view.size.height);
        if top <= table.rowHeight() || previous.items().is_empty() {
            return None;
        }
        let visible = table.rowsInRect(view);
        for index in visible.location..visible.location.saturating_add(visible.length) {
            let old = previous.items().get(index)?;
            let Some(position) = rows.position(old.id) else {
                continue;
            };
            let bounds = table.rectOfRow(index.try_into().ok()?);
            if bounds.origin.y + 0.5 < top || bounds.origin.y + bounds.size.height > bottom + 0.5 {
                continue;
            }
            let added = rows.items()[..position]
                .iter()
                .filter(|row| previous.position(row.id).is_none())
                .count();
            return Some(Anchor {
                id: old.id,
                position: position.try_into().ok()?,
                offset: bounds.origin.y - top,
                added,
            });
        }
        None
    }

    pub(in crate::macos) fn restore_anchor(&self, table: &NSTableView, anchor: Anchor) {
        let mut point = table.visibleRect().origin;
        let top = table.rectOfRow(anchor.position).origin.y - anchor.offset;
        if (point.y - top).abs() > 0.5 {
            point.y = top.max(0.);
            table.scrollPoint(point);
        }
        if anchor.added != 0 && table.visibleRect().origin.y > 0.5 {
            self.ivars().above.set(true);
            self.notify_above(anchor.id, anchor.added);
        }
    }

    pub(in crate::macos) fn clear_above(&self) {
        if !self.ivars().above.take() {
            return;
        }
        if let Some(row) = self.ivars().rows.borrow().items().first() {
            self.notify_above(row.id, 0);
        }
    }

    fn notify_above(&self, id: u64, count: usize) {
        let key = self.ivars().key;
        dispatch2::DispatchQueue::main().exec_async(move || {
            send(Event::Input(key, Input::RowsAbove(id, count)));
        });
    }
}
