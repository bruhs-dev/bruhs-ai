use super::{
    button, Background, ButtonBinding, ButtonGesture, ControlStyle, Key, Kind, Rect, View,
    WheelTarget,
};
use crate::{Control, Rgb};

pub(crate) const TRACK: f64 = 16.;
pub(crate) const INSET: f64 = 4.;
const MIN_THUMB: f64 = 48.;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Thumb {
    pub start: f64,
    pub size: f64,
    travel: f64,
}

impl Thumb {
    pub(crate) fn layout(track: f64, visible: f64, limit: f64, offset: f64) -> Option<Self> {
        let run = track - INSET * 2.;
        if limit <= 0.5 || visible <= 0. || run <= 0. {
            return None;
        }
        let size = (run * visible / (visible + limit)).max(MIN_THUMB).min(run);
        let travel = run - size;
        let start = INSET + travel * (offset / limit).clamp(0., 1.);
        Some(Self {
            start,
            size,
            travel,
        })
    }

    pub(crate) fn width(active: bool) -> f64 {
        if active {
            8.
        } else {
            6.
        }
    }

    pub(crate) fn fraction(self, position: f64, grab: f64) -> Option<f64> {
        (self.travel > 0.).then(|| ((position - INSET - grab) / self.travel).clamp(0., 1.))
    }
}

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
    thumb: Thumb,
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
        emit: &mut impl FnMut(Key, Control<A>, Rect, super::Placement),
    ) -> Option<Self> {
        let area = target.bounds;
        let thumb = Thumb::layout(area.height, area.height, target.limit, target.offset)?;
        if thumb.travel <= 0. || area.width <= TRACK {
            return None;
        }
        let track = Rect {
            x: area.x + area.width - TRACK,
            width: TRACK,
            ..area
        };
        let bar = Self {
            style,
            track,
            thumb,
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
        emit(key, control, track, super::Placement::default());
        Some(bar)
    }

    pub(crate) fn key(&self) -> Key {
        self.style.key
    }

    pub(super) fn width(&self) -> f64 {
        self.track.width
    }

    fn paint(&self, active: bool) -> Background {
        let width = Thumb::width(active);
        Background {
            bounds: Rect {
                x: self.track.x + TRACK - INSET - width,
                y: self.track.y + self.thumb.start,
                width,
                height: self.thumb.size,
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
            square: crate::SquareEdges::default(),
            header_of: None,
            focus: None,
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
            y - self.track.y - self.thumb.start
        } else {
            self.thumb.size / 2.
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
        bar.thumb
            .fraction(y - self.track.y, self.grab)
            .expect("draggable thumb")
            * self.limit
    }
}
