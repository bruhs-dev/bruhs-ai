use super::*;

const CHOICES: [(Key, &str, Option<bool>); 3] = [
    ("wrap-default", "Diffs and previews (default)", None),
    ("wrap-on", "Code, diffs, and previews", Some(true)),
    ("wrap-off", "Off", Some(false)),
];

impl Sidebar {
    pub(super) fn wrap_key(&self) -> Key {
        CHOICES
            .iter()
            .find(|choice| choice.2 == self.appearance.wrap_code)
            .map_or("wrap-default", |choice| choice.0)
    }

    pub(super) fn wrap_settings(&self) -> View<Action> {
        let theme = appearance::theme();
        let choices = CHOICES.map(|(key, name, wrap)| {
            let selected = wrap == self.appearance.wrap_code;
            let title = if selected {
                format!("✓  {name}")
            } else {
                name.to_owned()
            };
            let state = if selected { ", selected" } else { "" };
            button(key, title, edit(Edit::Wrap(wrap)))
                .height(36)
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    accessibility_label: Some(format!("Word wrap, {name}{state}")),
                    ..Default::default()
                })
                .background(if selected {
                    theme.selection
                } else {
                    theme.surface
                })
                .corner_radius(8)
        });
        column([
            label("wrap-heading", "Word wrap").height(28),
            column(choices)
                .padding(8)
                .gap(4)
                .background(theme.surface)
                .corner_radius(12)
                .height(132),
        ])
        .gap(8)
        .height(168)
    }

    pub(super) fn set_word_wrap(&mut self, wrap: Option<bool>, cx: &mut Context<Action>) {
        let previous = self.appearance.wrap_code;
        self.panel.set_default_wrap(wrap);
        if previous == wrap {
            return;
        }
        self.layout.wrapping = Some(appearance::Wrapping { wrap });
        self.appearance = self.appearance.with_code_wrap(wrap);
        if previous.unwrap_or_default() != wrap.unwrap_or_default() {
            for thread in self
                .threads
                .values_mut()
                .chain(self.archive.threads.values_mut())
            {
                thread.reply.reset_wrapping();
            }
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_wrap(wrap, cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}
