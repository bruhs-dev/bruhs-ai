use super::View;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FocusFill {
    pub focused: crate::Rgb,
    pub rest: crate::Rgb,
    pub parent: Option<u32>,
}

impl<A> View<A> {
    /// Paint this container's background in `color` while any control
    /// inside it holds keyboard focus, like CSS `:focus-within`. Requires a
    /// [`View::background`]. Hosts report focus with
    /// [`crate::Session::set_focus`].
    pub fn focus_background(mut self, color: crate::Rgb) -> Self {
        self.focus_fill = Some(color);
        self
    }
}
