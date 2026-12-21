use super::{App, Key, Session};

impl<M: App> Session<M> {
    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn restore_dialog_focus(&mut self, key: Key) {
        if self.context.focus.is_none() && self.dialog.is_some() && self.node(key).is_some() {
            self.context.focus(key);
        }
    }

    /// Record the control that holds keyboard focus, or None when no Peel
    /// control does. Hosts call this whenever the native first responder
    /// changes. Returns true when a [`crate::View::focus_background`] fill
    /// changed color, so the host repaints its backgrounds.
    pub fn set_focus(&mut self, focus: Option<Key>) -> bool {
        self.context.focused = focus;
        self.paint_fills()
    }

    /// The control the host last reported as focused.
    pub fn focused(&self) -> Option<Key> {
        self.context.focused()
    }

    /// Whether the focused control lies inside the fill at this index of
    /// [`Session::backgrounds`].
    pub fn holds_focus(&self, fill: usize) -> bool {
        let mut group = self
            .focused()
            .and_then(|key| self.node(key))
            .and_then(|node| node.focus_group);
        while let Some(index) = group {
            let Ok(index) = usize::try_from(index) else {
                return false;
            };
            if index == fill {
                return true;
            }
            group = self
                .backgrounds
                .get(index)
                .and_then(|background| background.state)
                .and_then(|state| state.parent);
        }
        false
    }

    pub(super) fn paint_fills(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.backgrounds.len() {
            let Some(state) = self.backgrounds[index].state else {
                continue;
            };
            let color = match (state.dropping, state.zone) {
                (Some(color), Some(zone)) if self.dropping == Some(zone) => color,
                _ => state
                    .focused
                    .filter(|_| {
                        self.holds_focus(index)
                            && state
                                .focus_control
                                .is_none_or(|control| self.focused() == Some(control))
                    })
                    .or_else(|| state.hovered.filter(|_| self.hover_fill == Some(index)))
                    .unwrap_or(state.rest),
            };
            let fill = &mut self.backgrounds[index];
            changed |= fill.color != color;
            fill.color = color;
        }
        changed
    }
}

#[cfg(test)]
#[path = "focus_tests.rs"]
mod tests;
