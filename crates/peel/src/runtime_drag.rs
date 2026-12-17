use super::{App, Control, Key, Rect, Session};
use crate::{RowTransfer, Rows};

/// Logical window points. Native hosts resolve the row on press, before
/// any recycling, scrolling or filtering can change its index.
#[derive(Clone, Copy, Debug)]
pub enum RowPointer {
    Press(Key, u64, f64, f64),
    Move(f64, f64),
    Release(f64, f64),
    Cancel,
}

/// A borrowed label for the current gesture. The host measures it once and
/// repositions the same native view without rebuilding any application views.
pub struct RowPreview<'a> {
    pub item: &'a crate::Item,
    pub accent: Option<crate::Rgb>,
    position: (f64, f64),
    viewport: Rect,
}
impl RowPreview<'_> {
    pub fn bounds(&self, measured_width: f64) -> Rect {
        let width = (measured_width + 24.)
            .clamp(48., 360.)
            .min(self.viewport.width);
        let height = 32_f64.min(self.viewport.height);
        Rect {
            x: (self.position.0 + 10.).clamp(0., self.viewport.width - width),
            y: (self.position.1 + 12.).clamp(0., self.viewport.height - height),
            width,
            height,
        }
    }
}

pub(super) struct Drag {
    source: Key,
    id: u64,
    rows: Option<Rows>,
    position: (f64, f64),
    group: Key,
    origin: (f64, f64),
    moved: bool,
    target: Option<(Key, Rect)>,
}

impl<M: App> Session<M> {
    fn transferable(&self, key: Key) -> Option<(&Rows, &RowTransfer<M::Action>)> {
        let node = self.node(key)?;
        match &node.control {
            Control::List {
                rows,
                transfer: Some(binding),
                ..
            } if node.scroll.is_none() => Some((rows, binding)),
            _ => None,
        }
    }

    pub(super) fn validate_drag(&mut self) {
        if self.drag.as_ref().is_some_and(|drag| drag.rows.is_none()) {
            return;
        }
        if let Some(mut drag) = self.drag.take() {
            let stale = !self
                .transferable(drag.source)
                .is_some_and(|(rows, binding)| {
                    binding.group == drag.group
                        && drag
                            .rows
                            .as_ref()
                            .is_some_and(|old| rows.same_snapshot(old))
                });
            if stale {
                drag.rows = None;
                drag.target = None;
            } else if drag.moved {
                drag.target = self.drop_at(&drag, drag.position.0, drag.position.1);
            }
            self.drag = Some(drag);
            self.paint_drop_target();
        }
    }

    fn drop_at(&self, drag: &Drag, x: f64, y: f64) -> Option<(Key, Rect)> {
        let (key, bounds) = self
            .backgrounds
            .iter()
            .rev()
            .filter(|b| b.scroll.is_none() && b.bounds.contains(x, y))
            .find_map(|b| Some((b.drop_list?, b.bounds)))
            .or_else(|| {
                self.nodes
                    .iter()
                    .find(|n| n.scroll.is_none() && n.bounds.contains(x, y))
                    .map(|n| (n.key, n.bounds))
            })?;
        (key != drag.source && self.transferable(key)?.1.group == drag.group)
            .then_some((key, bounds))
    }

    pub fn row_preview(&self) -> Option<RowPreview<'_>> {
        let drag = self.drag.as_ref().filter(|d| d.moved)?;
        let rows = drag.rows.as_ref()?;
        Some(RowPreview {
            item: &rows.items()[rows.position(drag.id)?],
            accent: rows.check_style.map(|s| s.selected),
            position: drag.position,
            viewport: self.bounds,
        })
    }

    pub fn row_drop_target(&self) -> Option<(Key, Rect)> {
        self.drag.as_ref()?.target
    }

    /// A consumed release must suppress the native click, even if the drag
    /// ended outside a target, was cancelled, or returned to its starting row.
    pub fn row_pointer(&mut self, event: RowPointer) -> bool {
        let before = self.row_drop_target();
        let consumed = self.track_row(event);
        if before != self.row_drop_target() {
            self.paint_drop_target();
        }
        consumed
    }

    fn paint_drop_target(&mut self) {
        let after = self.row_drop_target();
        let accent = after
            .and_then(|(key, _)| self.transferable(key)?.0.check_style.map(|s| s.selected))
            .or_else(|| self.model.theme().map(|theme| theme.selection));
        for fill in &mut self.backgrounds {
            fill.ring =
                accent.filter(|_| after.is_some_and(|(key, _)| fill.drop_list == Some(key)));
        }
    }

    fn track_row(&mut self, event: RowPointer) -> bool {
        let current = self.drag.take();
        if let RowPointer::Press(source, id, x, y) = event {
            let Some((rows, binding)) = self.transferable(source) else {
                return false;
            };
            if rows.position(id).is_none()
                || !self
                    .node(source)
                    .expect("mounted transfer source")
                    .bounds
                    .contains(x, y)
            {
                return false;
            }
            self.drag = Some(Drag {
                source,
                id,
                rows: Some(rows.clone()),
                position: (x, y),
                group: binding.group,
                origin: (x, y),
                moved: false,
                target: None,
            });
            return true;
        }
        let Some(mut drag) = current else {
            return false;
        };
        match event {
            RowPointer::Cancel => {
                let was_active = drag.rows.take().is_some();
                drag.target = None;
                self.drag = Some(drag);
                return was_active;
            }
            RowPointer::Move(x, y) if drag.rows.is_some() => {
                drag.position = (x, y);
                drag.moved |= (x - drag.origin.0).hypot(y - drag.origin.1) >= 4.;
                if drag.moved {
                    drag.target = self.drop_at(&drag, x, y);
                }
            }
            RowPointer::Release(x, y) => {
                if drag.moved && drag.rows.is_some() {
                    if let Some((target, _)) = self.drop_at(&drag, x, y) {
                        let Some((_, binding)) = self.transferable(drag.source) else {
                            return true;
                        };
                        self.dispatch((binding.action)(drag.id, target));
                    }
                }
                return drag.moved || drag.rows.is_none();
            }
            _ => {}
        }
        let consumed = drag.moved || drag.rows.is_none();
        self.drag = Some(drag);
        consumed
    }
}
