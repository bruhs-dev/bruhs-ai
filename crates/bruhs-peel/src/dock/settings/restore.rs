use super::*;
use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};

pub(super) const BUTTON: Key = "keyboard-restore";
pub(super) const CANCEL: Key = "keyboard-restore-cancel";

pub(super) fn prompt(bounds: Rect) -> Dialog<Action> {
    let width = (bounds.width - 32.).clamp(0., 460.);
    let height = (bounds.height - 32.).clamp(0., 192.);
    let cancel = edit(Edit::CancelRestore);
    Dialog {
        bounds: Rect {
            x: (bounds.width - width) / 2.,
            y: (bounds.height - height) / 2.,
            width,
            height,
        },
        body: column([
            heading("keyboard-restore-title", "Restore default shortcuts?").height(30),
            label(
                "keyboard-restore-text",
                "This removes custom shortcuts for built-in commands. Other commands keep their shortcuts.",
            ),
            row([
                button(CANCEL, "Cancel", cancel.clone()),
                button("keyboard-restore-confirm", "Restore defaults", edit(Edit::ConfirmRestore)),
            ])
            .height(34),
        ])
        .padding(16)
        .gap(8)
        .background(appearance::theme().window)
        .corner_radius(16),
        dismiss: cancel
    }
}

fn with_defaults_restored(rules: &[Keybinding]) -> (Vec<Keybinding>, Vec<usize>) {
    let defaults = default_keybindings();
    let mut remaining: Vec<_> = defaults.iter().collect();
    let mut next = Vec::with_capacity(rules.len());
    let mut removed = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        if let Some(index) = remaining
            .iter()
            .position(|default| default.command == rule.command)
        {
            next.push(remaining.remove(index).clone());
        } else if defaults
            .iter()
            .any(|default| default.command == rule.command)
        {
            removed.push(i);
        } else {
            next.push(rule.clone());
        }
    }
    next.extend(remaining.into_iter().cloned());
    (next, removed)
}

pub(in crate::dock) fn button_while_customized(rules: &[Keybinding]) -> Option<View<Action>> {
    (with_defaults_restored(rules).0 != rules).then(|| {
        appearance::controls().small_button(
            BUTTON,
            "Restore defaults",
            None,
            edit(Edit::Restore),
            bruhs_ui::controls::ButtonStyle::Outline,
            appearance::theme().window,
        )
    })
}

impl Sidebar {
    pub(super) fn restore_shortcuts(&mut self, origin: Key, cx: &mut Context<Action>) {
        let (next, removed) = with_defaults_restored(self.keybindings.rules());
        if next != self.keybindings.rules().as_slice() {
            self.keybindings = keyboard::Shortcuts::custom(next);
            self.shortcuts_saved(removed.into_iter().rev(), true, cx);
        }
        self.open_keyboard(origin, KEYBOARD, cx);
        cx.focus("keyboard-search");
    }
}
