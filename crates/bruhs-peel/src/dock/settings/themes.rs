use super::*;
use crate::appearance::choices::Field;

const ROWS: Key = "theme-choices";
#[derive(Clone)]
pub(crate) enum Change {
    Open(Field),
    Select(Field, u64),
    Close,
}

fn act(change: Change) -> Action {
    edit(Edit::Theme(change))
}

impl Field {
    fn control(self) -> (Key, Key, &'static str) {
        match self {
            Self::Scheme => ("theme-scheme", "theme-scheme-label", "Color scheme"),
            Self::Light => ("theme-light-family", "theme-light-label", "Light theme"),
            Self::Dark => ("theme-dark-family", "theme-dark-label", "Dark theme"),
        }
    }
}

impl Sidebar {
    pub(super) fn theme_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let mut views = Vec::new();
        let mut total = 0;
        for field in [Field::Scheme, Field::Light, Field::Dark] {
            let (key, title, name) = field.control();
            let (items, selected) = self.layout.themes.options(field);
            let label = label(title, name).height(24);
            let value = &items[selected];
            let button = button(key, format!("{value}  ⌄"), act(Change::Open(field)))
                .height(34)
                .background(theme.surface)
                .corner_radius(8)
                .control_style(ControlStyle {
                    text: theme.body,
                    accessibility_label: Some(format!("{name}, {value}")),
                    ..Default::default()
                });
            if width < 415. {
                views.push(column([label, button]).gap(4).height(62));
                total += 70;
            } else {
                views.push(row([label, button.width(246)]).center_items().height(38));
                total += 46;
            }
            if self.dock.settings.choosing_theme == Some(field) {
                let rows = Rows::new((0u64..).zip(items).map(|(i, label)| Item::new(i, label)))
                    .expect("unique theme rows");
                let height = 32 * u16::try_from(rows.items().len().min(6)).unwrap_or(6) + 2;
                let choose: fn(u64) -> Action = match field {
                    Field::Scheme => |i| act(Change::Select(Field::Scheme, i)),
                    Field::Light => |i| act(Change::Select(Field::Light, i)),
                    Field::Dark => |i| act(Change::Select(Field::Dark, i)),
                };
                views.push(
                    list_box(ROWS, name, rows, choose)
                        .wrap_navigation()
                        .initial_selection(selected as u64)
                        .height(height),
                );
                total += height + 8;
            }
        }
        column(views).gap(8).height(total - 8)
    }

    pub(super) fn theme_event(&mut self, change: Change, cx: &mut Context<Action>) {
        match change {
            Change::Open(field) => {
                self.dock.settings.choosing_theme = Some(field);
                cx.select(ROWS, self.layout.themes.options(field).1 as u64);
                cx.focus(ROWS);
            }
            Change::Close => {
                if let Some(field) = self.dock.settings.choosing_theme.take() {
                    cx.focus(field.control().0);
                }
            }
            Change::Select(field, id) => {
                if self.dock.settings.choosing_theme != Some(field) {
                    return;
                }
                let Ok(index) = usize::try_from(id) else {
                    return;
                };
                if self.layout.themes.select(field, index).is_none() {
                    return;
                }
                self.dock.settings.choosing_theme = None;
                cx.focus(field.control().0);
                self.apply_theme(cx);
            }
        }
    }
}

impl Sidebar {
    pub(super) fn apply_theme(&mut self, cx: &mut Context<Action>) {
        self.appearance = self.layout.themes.resolve(self.appearance);
        let _appearance = self.appearance.enter();
        for thread in self
            .threads
            .values_mut()
            .chain(self.archive.threads.values_mut())
        {
            thread.reply.reset_wrapping();
        }
        self.refresh();
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_theme(&self.layout.themes.edits, cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}
