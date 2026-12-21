use super::*;

impl<M: App> Host<M> {
    pub(super) fn tab_leaves_editor(&self, id: Key) -> bool {
        matches!(self.ui.node(id).map(|n|&n.control),Some(Control::Editor{style:Some(style),..}) if style.tab_moves_focus)
    }

    pub(super) fn tab_from(&self, control: &Mounted, reverse: bool) -> bool {
        let keys = self.key_views();
        let Some(index) = keys.iter().position(|view| *view == control.responder()) else {
            return false;
        };
        let step = if reverse { keys.len() - 1 } else { 1 };
        self.window
            .makeFirstResponder(Some(keys[(index + step) % keys.len()]))
    }

    pub(super) fn key_views(&self) -> Vec<&NSView> {
        self.ui
            .nodes()
            .iter()
            .filter_map(|node| {
                let control = self.mounted.get(node.key)?;
                let view = control.responder();
                let focusable = match &control.widget {
                    Widget::Button(button) => button.isEnabled() && !button.refusesFirstResponder(),
                    Widget::Field(field, _, _) => field.isEnabled() && view.acceptsFirstResponder(),
                    _ => view.acceptsFirstResponder(),
                };
                focusable.then_some(view)
            })
            .collect()
    }

    pub(super) fn tab_dismisses_dialog(&self, shift: bool, first: Option<&NSResponder>) -> bool {
        if self.covered.is_none()
            || first
                .and_then(|v| v.downcast_ref::<NSTextView>())
                .is_some_and(NSTextInputClient::hasMarkedText)
        {
            return false;
        }
        let focus = self
            .mounted
            .iter()
            .find_map(|(&key, control)| control.focused(first).then_some(key))
            .and_then(|key| self.ui.node(key))
            .map(crate::ShortcutFocus::from);
        self.ui.model().dismiss_shortcut(
            Shortcut {
                key: ShortcutKey::Tab,
                shift,
                primary: false,
                alt: false,
            },
            focus,
        )
    }
}
