use super::{App, Control, Input, Key, Rect, Session};
use crate::{Background, ButtonBinding, Rgb};
use std::ops::Range;

/// Pointer coordinates in logical window points. Keyboard activation remains
/// the ordinary button action. Dragging may continue outside the pressed row.
#[derive(Clone, Copy, Debug)]
pub enum ViewportPointer {
    Press(f64, f64),
    Move(f64, f64),
    Release(f64, f64),
    Cancel,
}

pub(super) struct Gesture {
    key: Key,
    binding: ButtonBinding,
    bounds: Rect,
    viewport: Rect,
    offset: f64,
    start: f64,
    step: f64,
    steps: u16,
    color: Rgb,
    preview: Option<Range<u16>>,
}

impl Gesture {
    fn interval(&self, y: f64) -> Option<Range<u16>> {
        if !y.is_finite() || ((y - self.start).abs() < 4. && self.preview.is_none()) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "Finite, integral, nonnegative steps clamped to the viewport's u16 count"
        )]
        let index = |n: f64| n.clamp(0., f64::from(self.steps)) as u16;
        let units = |y: f64| (y - self.viewport.y + self.offset) / self.step;
        let anchor = index(units(self.start).floor()).min(self.steps - 1);
        let end = index(units(y).round());
        let other = if end > anchor {
            end
        } else {
            index(units(y).floor())
        };
        Some(if other < anchor {
            other..anchor
        } else {
            anchor..other.max(anchor + 1)
        })
    }

    fn frame(&self, slots: &Range<u16>) -> Rect {
        let origin = self.viewport.y - self.offset;
        let y = (origin + f64::from(slots.start) * self.step).max(self.viewport.y);
        let end =
            (origin + f64::from(slots.end) * self.step).min(self.viewport.y + self.viewport.height);
        Rect {
            y,
            height: (end - y).max(0.),
            ..self.bounds
        }
    }

    fn paint(&self, fills: &mut Vec<Background>) {
        if let Some(slots) = &self.preview {
            fills.push(Background {
                scroll: None,
                bounds: self.frame(slots),
                color: self.color,
                radius: 5,
                drop_list: None,
                ring: None,
                square: crate::SquareEdges::default(),
                header_of: None,
                state: None,
            });
        }
    }
}

impl<M: App> Session<M> {
    fn range_start(&self, x: f64, y: f64) -> Option<Gesture> {
        let node = self
            .nodes
            .iter()
            .rev()
            .find(|n| n.scroll.is_none() && n.bounds.contains(x, y))?;
        let Control::Button {
            range: Some(range),
            binding: Some(binding),
            enabled: true,
            ..
        } = &node.control
        else {
            return None;
        };
        let crate::ButtonGesture::Selection(range) = range.as_ref() else {
            return None;
        };
        let target = self
            .viewports
            .iter()
            .rev()
            .find(|target| target.bounds.contains(x, y))?;
        Some(Gesture {
            key: node.key,
            binding: binding.clone(),
            bounds: node.bounds,
            viewport: target.bounds,
            offset: target.offset,
            start: y,
            step: range.step,
            steps: range.steps,
            color: range.color,
            preview: None,
        })
    }

    /// Update only the scrollbar fill on a native pointer crossing. A held
    /// thumb stays active even if the pointer crosses the track boundary.
    pub fn hover_scrollbar(&mut self, key: Key, over: bool) -> bool {
        let next = if over {
            if !self
                .viewports
                .iter()
                .any(|v| v.bar.as_ref().is_some_and(|b| b.key() == key))
            {
                return false;
            }
            Some(key)
        } else {
            self.scrollbar_hover.filter(|k| *k != key)
        };
        if self.scrollbar_hover == next {
            return false;
        }
        self.scrollbar_hover = next;
        self.paint_scrollbars();
        true
    }

    fn paint_scrollbars(&mut self) {
        let mut hovered = None;
        for target in &self.viewports {
            if let Some(bar) = &target.bar {
                let over = self.scrollbar_hover == Some(bar.key());
                if over {
                    hovered = self.scrollbar_hover;
                }
                let held = self
                    .scrollbar_drag
                    .as_ref()
                    .is_some_and(|d| d.matches(target));
                bar.show(&mut self.backgrounds, over || held);
            }
        }
        self.scrollbar_hover = hovered;
    }

    pub(super) fn validate_range(&mut self) {
        if self.scrollbar_drag.is_some() || self.scrollbar_hover.is_some() {
            self.scrollbar_drag = self
                .scrollbar_drag
                .take()
                .filter(|drag| self.viewports.iter().any(|v| drag.matches(v)));
            self.paint_scrollbars();
        }
        if let Some(mut old) = self.transfer.take() {
            if let Some(current) = self.transfer_start(old.origin.0, old.origin.1) {
                if current.key == old.key
                    && current.binding == old.binding
                    && current.id == old.id
                    && current.group == old.group
                    && current.bounds == old.bounds
                {
                    old.preview = false;
                    self.track_transfer(old);
                }
            }
        }
        if let Some(old) = self.range.take() {
            if let Some(mut current) =
                self.range_start(old.bounds.x + old.bounds.width / 2., old.start)
            {
                if current.key == old.key
                    && current.binding == old.binding
                    && current.bounds == old.bounds
                    && current.viewport == old.viewport
                    && current.offset == old.offset
                    && current.step == old.step
                    && current.steps == old.steps
                {
                    current.preview = old.preview;
                    current.paint(&mut self.backgrounds);
                    self.range = Some(current);
                }
            }
        }
    }

    fn drag_scrollbar(&mut self, event: ViewportPointer) -> bool {
        let Some(drag) = self.scrollbar_drag.take() else {
            return false;
        };
        let Some(target) = self.viewports.iter().find(|v| drag.matches(v)) else {
            return false;
        };
        let bar = target.bar.as_ref().expect("matched scrollbar");
        let active = matches!(
            event,
            ViewportPointer::Press(..) | ViewportPointer::Move(..)
        );
        bar.show(
            &mut self.backgrounds,
            active || self.scrollbar_hover == Some(bar.key()),
        );
        let y = match event {
            ViewportPointer::Press(_, y)
            | ViewportPointer::Move(_, y)
            | ViewportPointer::Release(_, y) => y,
            ViewportPointer::Cancel => return true,
        };
        let next = drag.offset(bar, y);
        if active {
            self.scrollbar_drag = Some(drag);
        }
        if next.is_finite() && (next - target.offset).abs() > 1e-7 {
            self.dispatch((target.change)(next));
        }
        true
    }

    /// The preview is a single trailing fill. Pointer motion does not mount
    /// controls or rebuild the view. Only a committed selection emits an action.
    pub fn viewport_pointer(&mut self, event: ViewportPointer) -> bool {
        if let ViewportPointer::Press(x, y) = event {
            self.viewport_pointer(ViewportPointer::Cancel);
            if self.viewports.is_empty() {
                return false;
            }
            self.scrollbar_drag = self
                .viewports
                .iter()
                .rev()
                .find(|v| v.bounds.contains(x, y))
                .and_then(|v| v.bar.as_ref()?.press(x, y, v.limit));
            if self.scrollbar_drag.is_some() {
                return self.drag_scrollbar(event);
            }
            self.transfer = self.transfer_start(x, y);
            if self.transfer.is_some() {
                return true;
            }
            self.range = self.range_start(x, y);
            return self.range.is_some();
        }
        if self.scrollbar_drag.is_some() {
            return self.drag_scrollbar(event);
        }
        if let Some(mut drag) = self.transfer.take() {
            if drag.preview {
                self.backgrounds.pop();
                drag.preview = false;
            }
            match event {
                ViewportPointer::Move(x, y) => {
                    drag.update(x, y);
                    self.track_transfer(drag);
                }
                ViewportPointer::Release(x, y) => {
                    drag.update(x, y);
                    if drag.moved {
                        if let Some((fill, action)) = self.drop_preview(&drag) {
                            self.dispatch_button(Some(fill.bounds), action);
                        }
                    } else if drag.bounds.contains(x, y) {
                        self.input(drag.key, Input::Activate);
                    }
                }
                _ => {}
            }
            return true;
        }
        let Some(mut gesture) = self.range.take() else {
            return false;
        };
        if gesture.preview.is_some() {
            self.backgrounds.pop();
        }
        match event {
            ViewportPointer::Move(_, y) => {
                gesture.preview = gesture.interval(y);
                gesture.paint(&mut self.backgrounds);
                self.range = Some(gesture);
            }
            ViewportPointer::Release(x, y) => {
                if let Some(slots) = gesture.interval(y) {
                    if let Some(Control::Button {
                        range: Some(range), ..
                    }) = self.node(gesture.key).map(|n| &n.control)
                    {
                        let crate::ButtonGesture::Selection(range) = range.as_ref() else {
                            return false;
                        };
                        let anchor = gesture.frame(&slots);
                        let action = (range.action)(slots);
                        self.dispatch_button(Some(anchor), action);
                    }
                } else if gesture.bounds.contains(x, y) {
                    self.input(gesture.key, Input::Activate);
                }
            }
            ViewportPointer::Cancel | ViewportPointer::Press(..) => {}
        }
        true
    }
}

pub(super) struct Transfer {
    key: Key,
    binding: ButtonBinding,
    bounds: Rect,
    group: Key,
    id: u64,
    origin: (f64, f64),
    position: (f64, f64),
    moved: bool,
    preview: bool,
}
impl Transfer {
    fn update(&mut self, x: f64, y: f64) {
        self.position = (x, y);
        self.moved |= (x - self.origin.0).abs() >= 4. || (y - self.origin.1).abs() >= 4.;
    }
}

impl<M: App> Session<M> {
    fn transfer_start(&self, x: f64, y: f64) -> Option<Transfer> {
        let node = self
            .nodes
            .iter()
            .rev()
            .find(|n| n.scroll.is_none() && n.bounds.contains(x, y))?;
        let Control::Button {
            range: Some(kind),
            binding: Some(binding),
            enabled: true,
            ..
        } = &node.control
        else {
            return None;
        };
        let crate::ButtonGesture::Drag { group, id } = **kind else {
            return None;
        };
        if !self
            .viewports
            .iter()
            .any(|v| v.drop_targets.iter().any(|t| t.group == group))
        {
            return None;
        }
        Some(Transfer {
            key: node.key,
            binding: binding.clone(),
            bounds: node.bounds,
            group,
            id,
            origin: (x, y),
            position: (x, y),
            moved: false,
            preview: false,
        })
    }

    fn drop_preview(&self, drag: &Transfer) -> Option<(Background, M::Action)> {
        let (x, y) = drag.position;
        let v = self
            .viewports
            .iter()
            .rev()
            .find(|v| v.bounds.contains(x, y))?;
        let content = v.content_bounds();
        if !content.contains(x, y) {
            return None;
        }
        let drop = v.drop_targets.iter().find(|d| d.group == drag.group)?;
        let hit = (drop.resolve)(crate::ViewportDrop {
            id: drag.id,
            press_y: drag.origin.1 - v.bounds.y + v.offset,
            x: x - v.bounds.x,
            y: y - v.bounds.y + v.offset,
            width: v.bounds.width,
            offset: v.offset,
        })?;
        let r = hit.bounds;
        let left = r.x.max(0.);
        let top = r.y.max(v.offset);
        let width = (r.x + r.width).min(content.width) - left;
        let height = (r.y + r.height).min(v.offset + v.bounds.height) - top;
        if !(width > 0. && height > 0.) {
            return None;
        }
        let bounds = Rect {
            x: v.bounds.x + left,
            y: v.bounds.y + top - v.offset,
            width,
            height,
        };
        Some((
            Background {
                bounds,
                color: hit.color,
                scroll: None,
                drop_list: None,
                ring: None,
                square: crate::SquareEdges::default(),
                radius: 6,
                header_of: None,
                state: None,
            },
            hit.action,
        ))
    }

    fn track_transfer(&mut self, mut drag: Transfer) {
        if drag.moved {
            if let Some((fill, _)) = self.drop_preview(&drag) {
                self.backgrounds.push(fill);
                drag.preview = true;
            }
        }
        self.transfer = Some(drag);
    }
}
