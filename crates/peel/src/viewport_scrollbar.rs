use super::{
    button, Background, ButtonBinding, ButtonGesture, ControlStyle, Key, Kind, Rect, View,
    WheelTarget,
};
use crate::{Control, Rgb};

const TRACK: f64 = 16.;
const INSET: f64 = 4.;
const MIN_THUMB: f64 = 48.;

pub(super) struct Scrollbar {
    key: Key,
    name: &'static str,
    binding: ButtonBinding,
    rest: Rgb,
    active: Rgb,
}

impl<A> View<A> {
    /// Add a draggable vertical scrollbar while content overflows. The
    /// layout callback still sees the full width. The last 16 points are
    /// reserved for input. A new binding cancels a pending drag.
    pub fn vertical_scrollbar(
        mut self,
        key: Key,
        name: &'static str,
        binding: &ButtonBinding,
        rest: Rgb,
        active: Rgb,
    ) -> Self {
        let Kind::Viewport(viewport) = &mut self.kind else {
            panic!("vertical_scrollbar requires a viewport")
        };
        viewport.scrollbar = Some(Scrollbar {
            key,
            name,
            binding: binding.clone(),
            rest,
            active,
        });
        self
    }
}

pub(crate) struct Bar {
    style: Scrollbar,
    track: Rect,
    thumb_y: f64,
    height: f64,
    travel: f64,
    fill: usize,
}

pub(crate) struct Drag {
    key: Key,
    binding: ButtonBinding,
    track: Rect,
    limit: f64,
    grab: f64,
}

impl Bar {
    pub(super) fn layout<A>(
        style: Scrollbar,
        target: &WheelTarget<A>,
        fills: &mut Vec<Background>,
        emit: &mut impl FnMut(Key, Control<A>, Rect, Option<Key>),
    ) -> Option<Self> {
        let area = target.bounds;
        let length = area.height - 2. * INSET;
        if target.limit <= 0. || length <= MIN_THUMB || area.width <= TRACK {
            return None;
        }
        let height = (length * area.height / (area.height + target.limit)).max(MIN_THUMB);
        let travel = length - height;
        let track = Rect {
            x: area.x + area.width - TRACK,
            width: TRACK,
            ..area
        };
        let thumb_y = area.y + INSET + travel * (target.offset / target.limit);
        let bar = Self {
            style,
            track,
            thumb_y,
            height,
            travel,
            fill: fills.len(),
        };
        fills.push(bar.paint(false));
        let next = if target.offset < target.limit {
            (target.offset + area.height).min(target.limit)
        } else {
            0.
        };
        let control = button(bar.style.key, "", (target.change)(next))
            .button_binding(&bar.style.binding)
            .control_style(ControlStyle {
                accessibility_label: Some(bar.style.name.into()),
                ..Default::default()
            });
        let Kind::Leaf(key, mut control) = control.kind else {
            unreachable!()
        };
        if let Control::Button { range, .. } = &mut control {
            *range = Some(Box::new(ButtonGesture::Scrollbar));
        }
        emit(key, control, track, None);
        Some(bar)
    }

    pub(crate) fn key(&self) -> Key {
        self.style.key
    }

    pub(super) fn width(&self) -> f64 {
        self.track.width
    }

    fn paint(&self, active: bool) -> Background {
        let width = if active { 8. } else { 6. };
        Background {
            bounds: Rect {
                x: self.track.x + TRACK - INSET - width,
                y: self.thumb_y,
                width,
                height: self.height,
            },
            color: if active {
                self.style.active
            } else {
                self.style.rest
            },
            radius: if active { 4 } else { 3 },
            scroll: None,
            drop_list: None,
            ring: None,
        }
    }

    pub(crate) fn show(&self, fills: &mut [Background], active: bool) {
        fills[self.fill] = self.paint(active);
    }

    pub(crate) fn press(&self, x: f64, y: f64, limit: f64) -> Option<Drag> {
        if !self.track.contains(x, y) {
            return None;
        }
        let grab = if self.paint(true).bounds.contains(x, y) {
            y - self.thumb_y
        } else {
            self.height / 2.
        };
        Some(Drag {
            key: self.style.key,
            binding: self.style.binding.clone(),
            track: self.track,
            limit,
            grab,
        })
    }
}

impl Drag {
    pub(crate) fn matches<A>(&self, target: &WheelTarget<A>) -> bool {
        target.bar.as_ref().is_some_and(|bar| {
            bar.style.key == self.key
                && bar.style.binding == self.binding
                && bar.track == self.track
                && target.limit == self.limit
        })
    }

    pub(crate) fn offset(&self, bar: &Bar, y: f64) -> f64 {
        ((y - self.track.y - INSET - self.grab) / bar.travel).clamp(0., 1.) * self.limit
    }
}
