use super::*;
use bruhs_models::calendar::picker::{parse_iso_date, step_month};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    New,
    Detail(u64),
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Open(Target),
    Step(i32),
    Pick(u32),
    Close,
}

fn command(cmd: Command) -> Action {
    edit(Edit::Date(cmd))
}

impl Target {
    fn key(self) -> Key {
        match self {
            Self::New => "task-due-picker",
            Self::Detail(_) => "task-detail-due-picker",
        }
    }

    pub(super) fn trigger(self) -> View<Action> {
        let button = button(self.key(), "Task due date", command(Command::Open(self)));
        if cfg!(target_os = "macos") {
            button
                .icon(appearance::icon(icons::CALENDAR, "").bytes)
                .width(30)
        } else {
            button
        }
    }
}

pub(super) struct Picker {
    target: Target,
    anchor: Option<Rect>,
    month: (i32, u32),
    selected: Option<(i32, u32, u32)>,
}

impl Picker {
    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let dismiss = command(Command::Close);
        let mut rows = crate::month_picker::rows(
            self.month,
            self.selected,
            |step| command(Command::Step(step)),
            |day| command(Command::Pick(day)),
        );
        let weeks = u8::try_from(rows.len() - 2).expect("at most six calendar weeks");
        rows.push(button("task-date-cancel", "Cancel", dismiss.clone()).height(28));
        let width = if cfg!(target_os = "macos") {
            256.
        } else {
            352.
        };
        let height = 100. + 30. * f64::from(weeks);
        let anchor = self.anchor.unwrap_or(Rect {
            x: bounds.x + (bounds.width - width) / 2.,
            y: bounds.y + (bounds.height - height) / 2. - 4.,
            ..Default::default()
        });
        Dialog {
            bounds: anchor.popover_below(bounds, (width, height), 4., 8.),
            body: column(rows)
                .padding(8)
                .gap(2)
                .background(appearance::theme().surface)
                .corner_radius(12),
            dismiss,
        }
    }
}

impl Sidebar {
    pub(super) fn due_date(&mut self, cmd: Command, cx: &mut Context<Action>) {
        let b = &mut self.dock.board;
        if let Command::Open(target) = cmd {
            let value = match target {
                Target::New => {
                    let Some(form) = &b.form else { return };
                    form.due.as_str()
                }
                Target::Detail(key) if b.selected == Some(key) && b.form.is_none() => {
                    let Some(i) = b.keys.index(key) else { return };
                    b.items[i].due_date.as_deref().unwrap_or_default()
                }
                _ => return,
            };
            let selected =
                parse_iso_date(value.trim()).filter(|&(y, _, _)| (1..=9999).contains(&y));
            let (y, m, _) = selected.unwrap_or_else(bruhs_ui::snooze::today);
            b.date = Some(Picker {
                target,
                anchor: cx.button_anchor(),
                month: (y, m),
                selected,
            });
            cx.focus(if (y, m) == (1, 1) {
                "next-month"
            } else {
                "previous-month"
            });
            return;
        }
        let Some(picker) = &mut b.date else { return };
        let (y, m) = picker.month;
        if let Command::Step(step) = cmd {
            picker.month = step_month(y, m, step).clamp((1, 1), (9999, 12));
            return;
        }
        let target = picker.target;
        b.date = None;
        cx.focus(target.key());
        if let Command::Pick(day) = cmd {
            let value = format!("{y:04}-{m:02}-{day:02}");
            match target {
                Target::New => b.update_form(form::Field::Due(value), cx),
                Target::Detail(key) if b.selected == Some(key) => {
                    self.change_task(details::Change::Due(value), cx)
                }
                _ => {}
            }
        }
    }
}
