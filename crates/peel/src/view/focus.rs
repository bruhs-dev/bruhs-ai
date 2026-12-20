use super::{Key, Placement, View};
use crate::Rgb;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StateFill {
    pub rest: Rgb,
    pub focused: Option<Rgb>,
    pub hovered: Option<Rgb>,
    pub focus_control: Option<Key>,
    pub parent: Option<u32>,
    pub dropping: Option<Rgb>,
    pub zone: Option<u32>,
    pub accepts: Option<Key>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct StateColors {
    focused: Option<Rgb>,
    hovered: Option<Rgb>,
    focus_control: Option<Key>,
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
            hovered: self.hovered,
            focus_control: self.focus_control,
            parent: parent.focus,
            dropping: self.dropping,
            zone: if self.accepts.is_some() {
                index
            } else {
                parent.zone
            },
            accepts: self.accepts,
        };
        if self.focused.is_some() || self.hovered.is_some() {
            parent.focus = index;
        }
        if self.accepts.is_some() {
            parent.zone = index;
        }
        Some(fill)
    }
}

impl<A> View<A> {
    /// Change an enabled button's background under the pointer. Requires
    /// a resting background. AppKit and GTK report window coordinates for
    /// buttons outside scroll areas. Focus and file drops take precedence.
    pub fn hover_background(mut self, color: Rgb) -> Self {
        assert!(
            matches!(
                self.kind,
                super::Kind::Leaf(_, super::Control::Button { .. })
            ),
            "hover_background requires a button"
        );
        self.state_fill.hovered = Some(color);
        self
    }

    /// Paint this container's background in `color` while any control
    /// inside it holds keyboard focus, like CSS `:focus-within`. Requires a
    /// [`View::background`]. A container with one point of padding around
    /// an inner background draws a focus ring this way. Hosts report focus
    /// with [`crate::Session::set_focus`]: AppKit, GTK and Win32 do, and iOS
    /// does not, so the background stays at rest there.
    pub fn focus_background(mut self, color: Rgb) -> Self {
        self.state_fill.focused = Some(color);
        self.state_fill.focus_control = None;
        self
    }

    /// Paint this container's background in `color` only while `control`,
    /// a control inside it, holds keyboard focus. Focus on any other control
    /// inside leaves the resting background, so a composer can ring for its
    /// text field alone. Requires a [`View::background`].
    pub fn focus_background_for(mut self, control: Key, color: Rgb) -> Self {
        self.state_fill.focused = Some(color);
        self.state_fill.focus_control = Some(control);
        self
    }

    /// Accept files dropped on this container. The drop reaches
    /// [`crate::App::drop_files`] with `zone`, and the background paints
    /// `highlight` while files hover over it. Requires a
    /// [`View::background`]. Inner fills can change too with
    /// [`View::drop_background`]. Editors inside the zone pass file drops to
    /// it instead of inserting their paths. Hosts report drags with
    /// [`crate::Session::drag_files`] and drops with
    /// [`crate::Session::drop_files`].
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
