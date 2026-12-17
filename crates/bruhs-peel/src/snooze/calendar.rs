use super::{Action, Event};
use bruhs_models::calendar::picker::{parse_trimmed_iso_datetime, step_month};
use peel::{button, column, input, label, row, View};

#[derive(Clone)]
pub(crate) enum Edit {
    Month(i32),
    Pick(u32),
    Hour(String),
    Minute(String),
}

pub(super) struct Calendar {
    year: i32,
    month: u32,
    hour: String,
    minute: String,
}

fn edit(event: Edit) -> Action {
    Action::Snooze(Event::Calendar(event))
}

impl Calendar {
    pub(super) fn new(value: &str) -> Self {
        let (year, month, _, hour, minute) =
            parse_trimmed_iso_datetime(value).unwrap_or_else(|| {
                let (y, m, d) = bruhs_ui::snooze::today();
                (y, m, d, 9, 0)
            });
        Self {
            year,
            month,
            hour: format!("{hour:02}"),
            minute: format!("{minute:02}"),
        }
    }

    pub(super) fn update(&mut self, event: Edit, when: &mut String) {
        let date = match event {
            Edit::Month(step) => {
                (self.year, self.month) = step_month(self.year, self.month, step);
                return;
            }
            Edit::Pick(day) => Some((self.year, self.month, day)),
            Edit::Hour(h) => {
                self.hour = h;
                None
            }
            Edit::Minute(m) => {
                self.minute = m;
                None
            }
        };
        let (y, m, d) = date
            .or_else(|| parse_trimmed_iso_datetime(when).map(|(y, m, d, ..)| (y, m, d)))
            .unwrap_or_else(bruhs_ui::snooze::today);
        let hour = self.hour.trim().parse::<u32>().unwrap_or(9).min(23);
        let minute = self.minute.trim().parse::<u32>().unwrap_or(0).min(59);
        *when = format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}");
    }

    pub(super) fn view(&self, value: &str) -> View<Action> {
        let selected = parse_trimmed_iso_datetime(value).map(|(y, m, d, ..)| (y, m, d));
        let mut body = crate::month_picker::rows(
            (self.year, self.month),
            selected,
            |step| edit(Edit::Month(step)),
            |day| edit(Edit::Pick(day)),
        );
        let done = Action::Snooze(Event::ToggleCalendar);
        body.push(
            row([
                input("snooze-hour", "Hour", &self.hour, |s| edit(Edit::Hour(s)))
                    .on_cancel(done.clone()),
                label("time-separator", ":").width(8),
                input("snooze-minute", "Minute", &self.minute, |s| {
                    edit(Edit::Minute(s))
                })
                .on_cancel(done.clone()),
                button("date-done", "Done", done).width(80),
            ])
            .center_items()
            .height(32),
        );
        column(body).gap(4)
    }
}
