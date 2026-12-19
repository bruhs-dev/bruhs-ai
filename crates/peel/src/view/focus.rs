use super::{Key, Placement, View};
use crate::Rgb;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StateFill {
    pub rest: Rgb,
    pub focused: Option<Rgb>,
    pub parent: Option<u32>,
    pub dropping: Option<Rgb>,
    pub zone: Option<u32>,
    pub accepts: Option<Key>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct StateColors {
    focused: Option<Rgb>,
    dropping: Option<Rgb>,
    accepts: Option<Key>,
}

impl StateColors {
    pub(crate) fn place(
        self,
        rest: Rgb,
        parent: &mut Placement,
        index: usize,
    ) -> Option<StateFill> {
        if self == Self::default() {
            return None;
        }
        let index = u32::try_from(index).ok();
        let fill = StateFill {
            rest,
            focused: self.focused,
            parent: parent.focus,
            dropping: self.dropping,
            zone: if self.accepts.is_some() {
                index
            } else {
                parent.zone
            },
            accepts: self.accepts,
        };
        if self.focused.is_some() {
            parent.focus = index;
        }
        if self.accepts.is_some() {
            parent.zone = index;
        }
        Some(fill)
    }
}

impl<A> View<A> {
    /// Paint this container's background in `color` while any control
    /// inside it holds keyboard focus, like CSS `:focus-within`. Requires a
    /// [`View::background`]. Hosts report focus with
    /// [`crate::Session::set_focus`].
    pub fn focus_background(mut self, color: Rgb) -> Self {
        self.state_fill.focused = Some(color);
        self
    }

    /// Accept files dropped on this container. The drop reaches
    /// [`crate::App::drop_files`] with `zone`, and the background paints
    /// `highlight` while files hover over it. Requires a
    /// [`View::background`]. Editors inside the zone pass file drops to it.
    pub fn accept_files(mut self, zone: Key, highlight: Rgb) -> Self {
        self.state_fill.accepts = Some(zone);
        self.state_fill.dropping = Some(highlight);
        self
    }

    /// Paint this background in `color` while files hover over the
    /// enclosing [`View::accept_files`] zone. Requires a [`View::background`].
    pub fn drop_background(mut self, color: Rgb) -> Self {
        self.state_fill.dropping = Some(color);
        self
    }
}
