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
    pub(super) fn key(self) -> Key {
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

const DAY_KEYS: [&str; 31] = [
    "day-1", "day-2", "day-3", "day-4", "day-5", "day-6", "day-7", "day-8", "day-9", "day-10",
    "day-11", "day-12", "day-13", "day-14", "day-15", "day-16", "day-17", "day-18", "day-19",
    "day-20", "day-21", "day-22", "day-23", "day-24", "day-25", "day-26", "day-27", "day-28",
    "day-29", "day-30", "day-31",
];
const MAC: bool = cfg!(target_os = "macos");
const CELL: u16 = 28;
const GRID_GAP: u16 = 2;
const PADDING: u16 = 12;
const WIDTH: f64 = if cfg!(target_os = "macos") {
    256.
} else {
    352.
};

pub(in crate::dock) fn month_grid(
    (year, month): (i32, u32),
    selected: Option<(i32, u32, u32)>,
    last_year: i32,
    step: impl Fn(i32) -> Action,
    pick: impl Fn(u32) -> Action,
) -> (View<Action>, u16) {
    use bruhs_models::calendar::picker::{month_grid, MONTHS, WEEKDAYS};
    use peel::{Rgb, TextStyle};
    let prose = appearance::prose();
    let ink = |index: usize| Some(Rgb::from_hex(prose.palette.text[index]));
    let medium = |size, foreground| TextStyle {
        font: appearance::medium(),
        size,
        foreground,
        ..prose.body
    };
    let index = usize::try_from(month.clamp(1, 12) - 1).expect("month index");
    let navigation = |key, name: &str, short: &str, icon, delta: i32, fallback: u16| {
        if !cfg!(target_os = "macos") {
            return button(key, short, step(delta))
                .control_style(ControlStyle {
                    accessibility_label: Some(name.into()),
                    ..Default::default()
                })
                .width(fallback)
                .height(CELL);
        }
        button(key, name, step(delta))
            .width(CELL)
            .height(CELL)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: ink(2),
                    ..prose.body
                },
                svg: Some(appearance::icon(icon, "").bytes),
                svg_size: Some(14),
                icon_only: true,
                ..Default::default()
            })
    };
    let header = row([
        navigation(
            "previous-month",
            "Previous month",
            "Previous",
            icons::CHEVRON_LEFT,
            -1,
            92,
        )
        .enabled((year, month) > (1, 1)),
        column([
            spacer().height(6),
            label("month", format!("{} {}", MONTHS[index], year)).control_style(ControlStyle {
                centered: true,
                text: medium(14, ink(0)),
                ..Default::default()
            }),
        ])
        .gap(0),
        navigation(
            "next-month",
            "Next month",
            "Next",
            icons::CHEVRON_RIGHT,
            1,
            72,
        )
        .enabled((year, month) < (last_year, 12)),
    ])
    .center_items()
    .height(CELL);
    let weekdays = row(WEEKDAYS.map(|day| {
        label(day, day).control_style(ControlStyle {
            centered: true,
            text: TextStyle {
                size: 12,
                foreground: ink(4),
                ..prose.body
            },
            line_height: MAC.then_some(18.),
            ..Default::default()
        })
    }))
    .gap(GRID_GAP)
    .height(18);
    let mut grid = Vec::new();
    for week in month_grid(year, month, false).chunks(7) {
        grid.push(
            row(week.iter().map(|date| {
                let Some((_, _, day)) = *date else {
                    return spacer();
                };
                let chosen = selected == *date;
                let cell = button(
                    DAY_KEYS[usize::try_from(day - 1).expect("day index")],
                    day.to_string(),
                    pick(day),
                )
                .width(CELL)
                .control_style(ControlStyle {
                    text: medium(
                        14,
                        if chosen {
                            Some(Rgb::from_hex(prose.palette.surface[0]))
                        } else {
                            ink(1)
                        },
                    ),
                    accessibility_label: Some(format!(
                        "{year:04}-{month:02}-{day:02}{}",
                        if chosen { ", selected" } else { "" }
                    )),
                    ..Default::default()
                });
                let cell = if chosen {
                    cell.background(Rgb::from_hex(prose.palette.accent[4]))
                        .corner_radius(4)
                } else {
                    cell
                };
                row([spacer(), cell, spacer()]).gap(0)
            }))
            .gap(GRID_GAP)
            .height(CELL),
        );
    }
    let weeks = u16::try_from(grid.len()).expect("at most six calendar weeks");
    let height = 2 + 2 * PADDING + CELL + 8 + 18 + 4 + weeks * (CELL + GRID_GAP) - GRID_GAP;
    let body = column([
        header,
        spacer().height(if MAC { 8 } else { 10 }),
        weekdays,
        spacer().height(if MAC { 4 } else { 2 }),
        column(grid).gap(GRID_GAP),
    ])
    .gap(0)
    .padding(PADDING);
    (body, height)
}

impl Picker {
    pub(super) fn dialog(&self, bounds: Rect, panel: Option<u16>) -> Dialog<Action> {
        let dismiss = command(Command::Close);
        let (grid, height) = month_grid(
            self.month,
            self.selected,
            9999,
            |delta| command(Command::Step(delta)),
            |day| command(Command::Pick(day)),
        );
        let height = f64::from(height);
        let anchor = match (self.target, self.anchor, panel) {
            (Target::Detail(_), Some(trigger), Some(width)) => {
                let field = panel::due_field(trigger, width);
                Rect {
                    x: field.x + field.width - WIDTH,
                    ..field
                }
            }
            (_, Some(anchor), _) => anchor,
            (_, None, _) => Rect {
                x: bounds.x + (bounds.width - WIDTH) / 2.,
                y: bounds.y + (bounds.height - height) / 2. - 4.,
                ..Default::default()
            },
        };
        Dialog {
            bounds: anchor.popover_below(bounds, (WIDTH, height), 4., 8.),
            body: appearance::controls().date_picker_panel(grid),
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
