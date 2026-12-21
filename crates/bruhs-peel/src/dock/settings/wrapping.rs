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

    pub(super) fn wrap_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let choices = CHOICES.map(|(key, name, wrap)| {
            let selected = wrap == self.appearance.wrap_code;
            let short = if cfg!(target_os = "macos") {
                match wrap {
                    None => "Default",
                    Some(true) => "All",
                    Some(false) => "Off",
                }
            } else {
                name
            };
            let title = if selected {
                format!("✓  {short}")
            } else {
                short.to_owned()
            };
            let state = if selected { ", selected" } else { "" };
            button(key, title, edit(Edit::Wrap(wrap)))
                .height(36)
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: !cfg!(target_os = "macos"),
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
        if cfg!(target_os = "macos") {
            let name = CHOICES
                .iter()
                .find(|choice| choice.2 == self.appearance.wrap_code)
                .expect("wrap mode")
                .1;
            let caption = column([
                label("wrap-heading", "Word wrap").height(22),
                label("wrap-description", name)
                    .height(20)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 12,
                            ..theme.secondary
                        },
                        ..Default::default()
                    }),
            ])
            .gap(0)
            .height(42);
            let selection = row(choices).gap(4).height(36);
            return if width >= 540. {
                row([
                    caption,
                    selection.width(if width >= 624. { 320 } else { 268 }),
                ])
                .center_items()
                .gap(8)
                .height(46)
            } else {
                column([caption, selection]).gap(4).height(82)
            };
        }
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
