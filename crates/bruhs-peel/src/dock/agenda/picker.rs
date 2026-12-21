use super::*;
use bruhs_models::calendar::picker::{parse_trimmed_iso_datetime as parse, step_month};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Endpoint {
    Start,
    End,
}

#[derive(Clone)]
pub(crate) enum Command {
    Open(u64, Endpoint),
    Step(u64, Endpoint, (i32, u32), i32),
    Pick(u64, Endpoint, (i32, u32), u32),
    Hour(String),
    Minute(String),
    Close,
}

pub(super) struct Picker {
    endpoint: Endpoint,
    month: (i32, u32),
    hour: String,
    minute: String,
}

fn command(command: Command) -> Action {
    edit(Edit::Picker(command))
}

impl Endpoint {
    fn key(self) -> Key {
        match self {
            Self::Start => "event-start-picker",
            Self::End => "event-end-picker",
        }
    }
    pub(super) fn field(
        self,
        field: View<Action>,
        owner: u64,
        open: bool,
        value: &str,
        enabled: bool,
    ) -> View<Action> {
        let title = match self {
            Self::Start => "Event start",
            Self::End => "Event end",
        };
        let text = parse(value).map_or_else(
            || "Select date and time".to_owned(),
            |(y, m, d, h, mi)| format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}"),
        );
        let trigger = button(
            self.key(),
            format!("{title}, {text}"),
            command(Command::Open(owner, self)),
        )
        .icon(appearance::icon(icons::CALENDAR, "").bytes)
        .width(28)
        .enabled(enabled)
        .toggled(open);
        row([trigger, field]).gap(3).center_items()
    }
}

impl Picker {
    fn new(endpoint: Endpoint, value: &str) -> Self {
        let (y, m, _, h, mi) = parse(value)
            .filter(|(year, ..)| (1..=9998).contains(year))
            .unwrap_or_else(|| {
                let (y, m, d) = bruhs_ui::snooze::today();
                (y, m, d, 9, 0)
            });
        Self {
            endpoint,
            month: (y, m),
            hour: format!("{h:02}"),
            minute: format!("{mi:02}"),
        }
    }
    fn write(&self, day: Option<u32>, value: &mut String) {
        let (y, m, d) = if let Some(day) = day {
            let (y, m) = self.month;
            if Date::new(y, m, day).is_none() {
                return;
            }
            (y, m, day)
        } else {
            parse(value).map_or_else(bruhs_ui::snooze::today, |(y, m, d, ..)| (y, m, d))
        };
        let hour = self.hour.trim().parse::<u32>().unwrap_or(9).min(23);
        let minute = self.minute.trim().parse::<u32>().unwrap_or(0).min(59);
        *value = format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}");
    }
    fn apply(&mut self, owner: u64, value: &mut String, cmd: Command) {
        let current =
            |id, endpoint, month| id == owner && endpoint == self.endpoint && month == self.month;
        let day = match cmd {
            Command::Step(id, endpoint, month, amount) if current(id, endpoint, month) => {
                self.month = step_month(month.0, month.1, amount).clamp((1, 1), (9998, 12));
                return;
            }
            Command::Pick(id, endpoint, month, day) if current(id, endpoint, month) => Some(day),
            Command::Hour(hour) => {
                self.hour = hour;
                None
            }
            Command::Minute(minute) => {
                self.minute = minute;
                None
            }
            _ => return,
        };
        self.write(day, value);
    }
    pub(super) fn panel(&self, owner: u64, form: &EventForm) -> View<Action> {
        let endpoint = self.endpoint;
        let month = self.month;
        let value = if endpoint == Endpoint::Start {
            &form.start
        } else {
            &form.end
        };
        let selected = parse(value).map(|(y, m, d, ..)| (y, m, d));
        let (grid, height) = super::super::tasks::month_grid(
            month,
            selected,
            9998,
            |delta| command(Command::Step(owner, endpoint, month, delta)),
            |day| command(Command::Pick(owner, endpoint, month, day)),
        );
        let field = |key, name: &'static str, value: &str, change: fn(String) -> Action| {
            peel::input(key, name, value, change)
                .on_submit(command(Command::Close))
                .select_on_focus()
                .width(56)
                .height(34)
                .control_style(ControlStyle {
                    accessibility_label: Some(name.into()),
                    text_padding: Some((6, 4)),
                    centered: true,
                    text: style::neon(14, appearance::prose().palette.text[1]),
                    fill: Some(appearance::theme().window),
                    radius: 5,
                    ..Default::default()
                })
        };
        let time = row([
            spacer(),
            style::heading("time-label", "Time").width(34),
            field("picker-hour", "Hour", &self.hour, |s| {
                command(Command::Hour(s))
            }),
            label("time-colon", ":").width(7),
            field("picker-minute", "Minute", &self.minute, |s| {
                command(Command::Minute(s))
            }),
            spacer(),
        ])
        .gap(7)
        .height(36)
        .center_items();
        let content = column([grid.height(height), time, spacer().height(10)]).gap(0);
        let card = appearance::controls().date_picker_panel(content).width(256);
        if endpoint == Endpoint::Start {
            row([card, spacer()])
        } else {
            row([spacer(), card])
        }
        .gap(0)
        .height(height + 48)
    }
}

impl EventForm {
    pub(super) fn picker_open(&self, endpoint: Endpoint) -> bool {
        self.picker.as_ref().is_some_and(|p| p.endpoint == endpoint)
    }
    pub(super) fn handle_picker(
        &mut self,
        owner: u64,
        cmd: &Edit,
        cx: &mut Context<Action>,
    ) -> bool {
        match cmd {
            Edit::Picker(Command::Open(id, endpoint))
                if *id == owner && (!self.event.all_day || *endpoint == Endpoint::Start) =>
            {
                self.colors = false;
                if self.picker_open(*endpoint) {
                    self.picker = None;
                    cx.focus(endpoint.key());
                } else {
                    let value = if *endpoint == Endpoint::Start {
                        &self.start
                    } else {
                        &self.end
                    };
                    self.picker = Some(Box::new(Picker::new(*endpoint, value)));
                    cx.focus("picker-hour");
                }
                true
            }
            Edit::Cancel | Edit::Picker(Command::Close) if self.picker.is_some() => {
                if let Some(picker) = self.picker.take() {
                    cx.focus(picker.endpoint.key());
                }
                true
            }
            Edit::Picker(c) => {
                if let Some(p) = self.picker.as_mut() {
                    let value = if p.endpoint == Endpoint::Start {
                        &mut self.start
                    } else {
                        &mut self.end
                    };
                    p.apply(owner, value, c.clone());
                }
                true
            }
            _ => {
                self.picker = None;
                false
            }
        }
    }
}
