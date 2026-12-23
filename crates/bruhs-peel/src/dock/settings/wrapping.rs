use super::*;

const CHOICES: [(Key, &str, Option<bool>); 3] = [
    ("wrap-default", "Diffs and previews (default)", None),
    ("wrap-on", "Code, diffs, and previews", Some(true)),
    ("wrap-off", "Off", Some(false)),
];

const WRAP: Key = "settings-word-wrap";
const LIST: Key = "wrap-choices";

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Close,
    Pick(u64),
}

fn act(change: Change) -> Action {
    edit(Edit::WrapMenu(change))
}

impl Sidebar {
    fn wrap_index(&self) -> usize {
        CHOICES
            .iter()
            .position(|choice| choice.2 == self.appearance.wrap_code)
            .unwrap_or_default()
    }

    pub(super) fn wrap_key(&self) -> Key {
        if cfg!(target_os = "macos") {
            WRAP
        } else {
            CHOICES[self.wrap_index()].0
        }
    }

    pub(super) fn wrap_rows(&self, s: &parts::Style) -> Vec<(View<Action>, u16)> {
        let at = self.wrap_index();
        let name = "Word wrap";
        let control = parts::dropdown(WRAP, name, CHOICES[at].1, act(Change::Open), s);
        let mut rows = vec![
            parts::Setting::new(("wrap-heading", "wrap-description"), name, "").view(
                Some(control),
                (parts::CONTROL_WIDTH, parts::SELECT_HEIGHT),
                s,
            ),
        ];
        if self.dock.settings.wrap_open {
            let names = CHOICES.map(|choice| choice.1.to_owned()).to_vec();
            let pick: fn(u64) -> Action = |id| act(Change::Pick(id));
            rows.push(parts::choices((LIST, name), names, Some(at), pick, s));
        }
        rows
    }

    pub(super) fn wrap_event(&mut self, change: Change, cx: &mut Context<Action>) {
        let settings = &mut self.dock.settings;
        if !matches!(self.dock.overlay, Overlay::Settings(_)) || !settings.appearance_active() {
            return;
        }
        match change {
            Change::Open => {
                settings.choosing_theme = None;
                settings.wrap_open = true;
                cx.select(LIST, self.wrap_index() as u64);
                cx.focus(LIST);
                return;
            }
            Change::Pick(id) if settings.wrap_open => {
                let choice = usize::try_from(id).ok().and_then(|at| CHOICES.get(at));
                let Some(choice) = choice else {
                    return;
                };
                self.set_word_wrap(choice.2, cx);
            }
            Change::Close if settings.wrap_open => {}
            _ => return,
        }
        self.dock.settings.wrap_open = false;
        cx.focus(WRAP);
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
