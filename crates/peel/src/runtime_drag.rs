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
    /// A move that also names the source list's row under the pointer.
    /// Hosts send it so a [`crate::View::movable_rows`] list can take the row.
    MoveOver(f64, f64, Option<RowSpot>),
    /// A release that also names the source list's row under the pointer.
    ReleaseOver(f64, f64, Option<RowSpot>),
}

/// Where a row dragged within its own list would land: beside row `id`,
/// below it when `after` is set. A section header's id means onto that
/// section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowSpot {
    pub id: u64,
    pub after: bool,
}

/// A spot [`crate::App::move_row`] accepts, and the action a drop there runs.
pub struct RowMove<A> {
    pub action: A,
    /// A short word the drag preview shows, such as "Pin".
    pub badge: Option<&'static str>,
}

/// A borrowed label for the current gesture. The host measures it once and
/// repositions the same native view without rebuilding any application views.
pub struct RowPreview<'a> {
    pub item: &'a crate::Item,
    pub accent: Option<crate::Rgb>,
    /// What dropping at the current spot does, from [`RowMove::badge`].
    pub badge: Option<&'static str>,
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
    spot: Option<RowSpot>,
    badge: Option<&'static str>,
}

impl<M: App> Session<M> {
    fn drag_area(&self, key: Key) -> Option<&crate::ScrollArea> {
        self.scroll_areas()
            .iter()
            .find(|a| a.key == key && a.horizontal())
    }

    fn drag_hit(&self, scroll: Option<Key>, bounds: Rect, x: f64, y: f64) -> Option<Rect> {
        let Some(key) = scroll else {
            return bounds.contains(x, y).then_some(bounds);
        };
        let viewport = self.drag_area(key)?.viewport;
        if !viewport.contains(x, y) {
            return None;
        }
        let left = viewport.x + bounds.x - self.scroll_offset(key).unwrap_or_default();
        let top = viewport.y + bounds.y;
        let rect = Rect {
            x: left.max(viewport.x),
            y: top.max(viewport.y),
            width: (left + bounds.width).min(viewport.x + viewport.width) - left.max(viewport.x),
            height: (top + bounds.height).min(viewport.y + viewport.height) - top.max(viewport.y),
        };
        rect.contains(x, y).then_some(rect)
    }

    fn transferable(&self, key: Key) -> Option<(&Rows, &RowTransfer<M::Action>)> {
        let node = self.node(key)?;
        match &node.control {
            Control::List {
                rows,
                transfer: Some(binding),
                ..
            } if node.scroll.is_none_or(|key| self.drag_area(key).is_some()) => {
                Some((rows, &**binding))
            }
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
                drag.spot = None;
                drag.badge = None;
            } else if drag.moved {
                drag.target = self.drop_at(&drag, drag.position.0, drag.position.1);
                let spot = drag.spot.filter(|_| drag.target.is_none());
                self.aim(&mut drag, spot);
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
            .find_map(|b| Some((b.drop_list?, self.drag_hit(b.scroll, b.bounds, x, y)?)))
            .or_else(|| {
                self.nodes
                    .iter()
                    .filter(|n| !matches!(n.control, Control::Group(_)))
                    .find_map(|n| Some((n.key, self.drag_hit(n.scroll, n.bounds, x, y)?)))
            })?;
        let cross = self.transferable(drag.source)?.1.action.is_some();
        let binding = self.transferable(key)?.1;
        (cross && key != drag.source && binding.action.is_some() && binding.group == drag.group)
            .then_some((key, bounds))
    }

    fn aim(&self, drag: &mut Drag, spot: Option<RowSpot>) {
        let accepted = spot
            .filter(|_| {
                self.transferable(drag.source)
                    .is_some_and(|(_, b)| b.within)
            })
            .and_then(|spot| Some((spot, self.model.move_row(drag.source, drag.id, spot)?)));
        drag.spot = accepted.as_ref().map(|(spot, _)| *spot);
        drag.badge = accepted.and_then(|(_, accepted)| accepted.badge);
    }

    /// The accepted spot inside the source list of a row moving within it.
    /// Hosts mark it, for example with a line between rows.
    pub fn row_move_spot(&self) -> Option<(Key, RowSpot)> {
        let drag = self.drag.as_ref().filter(|d| d.moved && d.rows.is_some())?;
        Some((drag.source, drag.spot?))
    }

    pub fn row_preview(&self) -> Option<RowPreview<'_>> {
        let drag = self.drag.as_ref().filter(|d| d.moved)?;
        let rows = drag.rows.as_ref()?;
        Some(RowPreview {
            item: &rows.items()[rows.position(drag.id)?],
            accent: rows.check_style.map(|s| s.selected),
            badge: drag.badge,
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
        let before = (self.row_drop_target(), self.row_move_spot());
        let consumed = self.track_row(event);
        if before != (self.row_drop_target(), self.row_move_spot()) {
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
            let node = self.node(source).expect("mounted transfer source");
            if rows.position(id).is_none()
                || self.drag_hit(node.scroll, node.bounds, x, y).is_none()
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
                spot: None,
                badge: None,
            });
            return true;
        }
        let Some(mut drag) = current else {
            return false;
        };
        let event = match event {
            RowPointer::Move(x, y) => RowPointer::MoveOver(x, y, None),
            RowPointer::Release(x, y) => RowPointer::ReleaseOver(x, y, None),
            event => event,
        };
        match event {
            RowPointer::Cancel => {
                let was_active = drag.rows.take().is_some();
                drag.target = None;
                drag.spot = None;
                drag.badge = None;
                self.drag = Some(drag);
                return was_active;
            }
            RowPointer::MoveOver(x, y, spot) if drag.rows.is_some() => {
                drag.position = (x, y);
                drag.moved |= (x - drag.origin.0).hypot(y - drag.origin.1) >= 4.;
                if drag.moved {
                    drag.target = self.drop_at(&drag, x, y);
                    let spot = spot.filter(|_| drag.target.is_none());
                    self.aim(&mut drag, spot);
                }
            }
            RowPointer::ReleaseOver(x, y, spot) => {
                if drag.moved && drag.rows.is_some() {
                    let Some((_, binding)) = self.transferable(drag.source) else {
                        return true;
                    };
                    let cross = binding.action;
                    if let Some((target, _)) = self.drop_at(&drag, x, y) {
                        if let Some(action) = cross {
                            self.dispatch(action(drag.id, target));
                        }
                    } else if let Some(accepted) = spot
                        .filter(|_| binding.within)
                        .and_then(|spot| self.model.move_row(drag.source, drag.id, spot))
                    {
                        self.dispatch(accepted.action);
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
