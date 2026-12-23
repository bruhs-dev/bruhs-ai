use super::*;
use std::sync::OnceLock;

macro_rules! month_keys {
    ($($n:literal),*) => {
        const DATES:[Key;42]=[$(concat!("calendar-cell-",$n)),*];
        const CREATE:[Key;42]=[$(concat!("month-create-",$n)),*];
        const LABELS:[Key;42]=[$(concat!("month-date-",$n)),*];
        const MORE:[Key;42]=[$(concat!("calendar-more-",$n)),*];
        const RECORDS:[[Key;3];42]=[$([concat!("calendar-record-",$n,"-0"),concat!("calendar-record-",$n,"-1"),concat!("calendar-record-",$n,"-2")]),*];
    }
}
month_keys!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41
);

#[derive(Default)]
pub(super) struct Month {
    days: Vec<DayCell>,
    ordered: Vec<Occurrence>,
}

struct Occurrence {
    span: std::ops::Range<usize>,
    index: usize,
}

struct DayCell {
    date: Date,
    records: Vec<Pill>,
    rows: OnceLock<Rows>,
    create: peel::ButtonBinding,
    list: peel::ButtonBinding,
}

struct Pill {
    index: usize,
    binding: peel::ButtonBinding,
    task: bool,
    provider: bool,
    color: Option<String>,
}

impl Month {
    fn day(&self, key: Key) -> Option<(usize, &DayCell)> {
        let i = DATES
            .iter()
            .position(|k| *k == key)
            .or_else(|| MORE.iter().position(|k| *k == key))?;
        self.days
            .get(i)
            .filter(|d| !d.records.is_empty())
            .map(|day| (i, day))
    }

    pub(super) fn list<'a>(&'a self, key: Key, agenda: &Agenda) -> Option<(Date, &'a Rows)> {
        let (i, day) = self.day(key)?;
        let records = day.rows.get_or_init(|| {
            let items = self
                .ordered
                .iter()
                .filter(|entry| entry.span.contains(&i))
                .map(|entry| day_item(agenda, entry.index, day.date));
            Rows::new(items)
                .expect("each record occurs once on this date")
                .with_cells(32, day_row)
        });
        Some((day.date, records))
    }
}

impl Agenda {
    pub(in crate::dock::agenda) fn month_date_origin(key: Key) -> Option<Key> {
        let i = RECORDS
            .iter()
            .position(|keys| keys.contains(&key))
            .or_else(|| CREATE.iter().position(|k| *k == key))
            .or_else(|| MORE.iter().position(|k| *k == key))
            .or_else(|| DATES.iter().position(|k| *k == key))?;
        Some(DATES[i])
    }
    pub(super) fn month_entries(&self, tasks: &[Arc<Task>]) -> Month {
        let (first, len) = self.range();
        let days = (0..len)
            .map(|day| DayCell {
                date: first + Span::days(day),
                records: vec![],
                rows: OnceLock::new(),
                create: Default::default(),
                list: Default::default(),
            })
            .collect();
        let mut month = Month {
            days,
            ordered: Vec::with_capacity(self.targets.len()),
        };
        let mut order = (0..self.targets.len()).collect::<Vec<_>>();
        order.sort_by_cached_key(|&index| self.record_order(self.rows.items()[index].id));
        for index in order {
            let target = self.targets[index];
            let (start, stop, color) = match target {
                Target::Task(i) => {
                    let Some(date) = usize::try_from(i)
                        .ok()
                        .and_then(|i| tasks.get(i))
                        .and_then(|task| task.due_date.as_deref())
                        .and_then(|s| Date::parse(s, "%Y-%m-%d").ok())
                    else {
                        continue;
                    };
                    (date, date, None)
                }
                Target::Note(_) => continue,
                Target::Event(_) | Target::Provider(_) => {
                    let event = match target {
                        Target::Event(i) => &self.events[i],
                        Target::Provider(i) => &self.provider[i],
                        _ => unreachable!(),
                    };
                    let Some((start, end)) = times(event) else {
                        continue;
                    };
                    (
                        start.date(),
                        end.date() - Span::days(i64::from(end == cal::at_hour(end.date(), 0))),
                        event.color.clone(),
                    )
                }
            };
            let left = (start.unix_days() - first.unix_days()).clamp(0, len);
            let right = (stop.unix_days() - first.unix_days() + 1).clamp(0, len);
            if right <= left {
                continue;
            }
            let span = usize::try_from(left).expect("month index")
                ..usize::try_from(right).expect("month end");
            for cell in &mut month.days[span.clone()] {
                if cell.records.len() < 3 {
                    cell.records.push(Pill {
                        index,
                        binding: Default::default(),
                        provider: matches!(target, Target::Provider(_)),
                        task: matches!(target, Target::Task(_)),
                        color: color.clone(),
                    });
                }
            }
            month.ordered.push(Occurrence { span, index });
        }
        month
    }

    pub(super) fn create_on_date(&mut self, date: Date, key: Key, cx: &mut Context<Action>) {
        let (first, days) = self.range();
        let index = date.unix_days() - first.unix_days();
        if self.editing() || self.mode != Mode::Month || !(0..days).contains(&index) {
            return;
        }
        let Some(anchor) = cx.button_anchor() else {
            return;
        };
        let mut f = EventForm::at(cal::at_hour(date, 9));
        f.quick = Some(anchor);
        self.grid_return = Some(key);
        self.begin(Form::Event(f), cx);
    }

    pub(in crate::dock::agenda) fn month_weeks(
        &self,
        height: f64,
        width: f64,
        week_keys: [Key; 6],
    ) -> Vec<View<Action>> {
        let row_height = ((height - 37.) / 6.).max(0.);
        let lines = [56., 80., 104.]
            .iter()
            .filter(|&&cut| row_height >= cut)
            .count();
        let today = cal::now().date();
        self.blocks
            .month
            .days
            .chunks(7)
            .zip(week_keys)
            .enumerate()
            .map(|(week, (days, week_key))| {
                row(days.iter().enumerate().map(|(slot, day)| {
                    let index = week * 7 + slot;
                    day.cell(
                        index,
                        self,
                        self.counts[index],
                        lines,
                        today,
                        (slot == 0 && width >= 490.).then_some(week_key),
                    )
                }))
                .gap(1)
            })
            .collect()
    }
}

impl Pill {
    fn button(&self, key: Key, rows: &Rows) -> View<Action> {
        let record = &rows.items()[self.index];
        let name = &*record.label;
        let label = if self.task {
            format!("Open task {name}, due this day")
        } else if self.provider {
            format!("Open Google event {name}, read only")
        } else {
            format!("Open event {name}")
        };
        let palette = appearance::prose().palette;
        let ink = Rgb::from_hex(palette.text[if self.task { 4 } else { 3 }]);
        let dot = if self.task {
            spacer()
                .background(appearance::theme().window)
                .background_inset(1)
                .corner_radius(3)
        } else {
            spacer()
        };
        let dot = column([dot])
            .background(if self.task {
                ink
            } else {
                card::color(self.color.as_deref())
            })
            .corner_radius(3)
            .width(6)
            .height(6);
        let decoration = row([spacer().width(2), dot, spacer()])
            .gap(0)
            .center_items();
        let action = button(
            key,
            name,
            edit(Edit::Block(record.id, key, self.binding.clone())),
        )
        .button_binding(&self.binding)
        .control_style(ControlStyle {
            text: TextStyle {
                size: if self.task { 11 } else { 12 },
                foreground: Some(ink),
                ..appearance::small_action()
            },
            text_padding: Some((11, 0)),
            leading: true,
            accessibility_label: Some(label),
            ..Default::default()
        });
        peel::overlay(action, decoration).height(24)
    }
}

impl DayCell {
    fn cell(
        &self,
        index: usize,
        a: &Agenda,
        count: usize,
        lines: usize,
        today: Date,
        week: Option<Key>,
    ) -> View<Action> {
        let date = self.date;
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let number = date.day().to_string();
        let title = format!(
            "Show {count} {} on {}",
            if count == 1 { "record" } else { "records" },
            date.format("%A, %B %-d")
        );
        let empty = count == 0;
        let opener = if empty { DATES[index] } else { CREATE[index] };
        let create = button(opener, "", edit(Edit::MonthCreate(date, opener)))
            .button_binding(&self.create)
            .control_style(ControlStyle {
                accessibility_label: Some(format!(
                    "Create event on {}",
                    date.format("%A, %B %-d, %Y")
                )),
                ..Default::default()
            });
        let key = DATES[index];
        let number = if empty {
            label(LABELS[index], number)
        } else {
            button(key, number, edit(Edit::GridList(key))).button_binding(&self.list)
        };
        let color = if date == today {
            palette.surface[0]
        } else if date.month() == a.anchor.month() {
            palette.text[2]
        } else {
            palette.text[4]
        };
        let mut number = number
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    size: 13,
                    foreground: Some(Rgb::from_hex(color)),
                    ..theme.body
                },
                centered: true,
                accessibility_label: (!empty).then(|| title.clone()),
                ..Default::default()
            })
            .width(24)
            .height(24);
        if date == today {
            number = number
                .background(Rgb::from_hex(palette.accent[4]))
                .background_inset(2)
                .corner_radius(10);
        }
        if empty && date != today {
            number = number.height(16);
        }
        let mut header = vec![number];
        if !empty && lines == 0 && week.is_none() {
            header.push(
                spacer()
                    .width(4)
                    .height(4)
                    .corner_radius(2)
                    .background(Rgb::from_hex(palette.accent[4])),
            );
        }
        header.push(spacer());

        if let Some(key) = week {
            header.push(view::week_number(key, date));
        }
        let capacity = if count > lines {
            lines.saturating_sub(1)
        } else {
            lines
        };
        let mut contents = vec![row(header).gap(0).center_items().height(24)];
        for (record, key) in self.records.iter().zip(RECORDS[index]).take(capacity) {
            contents.push(record.button(key, &a.rows));
        }
        if count > lines && lines > 0 {
            let key = MORE[index];
            contents.push(
                button(
                    key,
                    format!("+{} more", count - capacity),
                    edit(Edit::GridList(key)),
                )
                .button_binding(&self.list)
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    leading: true,
                    text_padding: Some((2, 0)),
                    accessibility_label: Some(title),
                    ..Default::default()
                })
                .height(24),
            );
        }
        contents.push(spacer());
        let content = column(contents)
            .gap(0)
            .padding_xy(4, if lines == 0 { 1 } else { 4 });
        if empty {
            peel::overlay(content, create)
        } else {
            peel::overlay(create, content)
        }
        .background(theme.window)
    }
}

fn day_item(agenda: &Agenda, index: usize, date: Date) -> Item {
    let mut item = agenda.rows.items()[index].clone();
    let event = match agenda.targets[index] {
        Target::Event(i) => &agenda.events[i],
        Target::Provider(i) => &agenda.provider[i],
        _ => return item,
    };
    let (start, _) = times(event).expect("month event interval");
    let when = if event.all_day {
        "All day".to_string()
    } else if start.date() < date {
        "Continues".to_string()
    } else {
        start.format(clock_format::pattern()).to_string()
    };
    item.status = Some(card::color(event.color.as_deref()));
    item.leading(when)
}

fn day_row(item: &Item, theme: peel::Theme) -> View<()> {
    let style = ControlStyle {
        text: TextStyle {
            size: 12,
            ..theme.body
        },
        truncate_tail: true,
        ..Default::default()
    };
    let mut cells = Vec::new();
    if let Some(ink) = item.status {
        cells.push(spacer().width(6).height(6).corner_radius(3).background(ink));
        if item.trailing.is_some() {
            cells.push(
                label("month-source", "G")
                    .control_style(style.clone())
                    .width(12)
                    .height(17),
            );
        }
        cells.push(
            label("month-start", item.leading.as_deref().unwrap_or_default())
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 12,
                        ..theme.secondary
                    },
                    ..Default::default()
                })
                .width(79)
                .height(18),
        );
    } else {
        cells.push(
            column([spacer()
                .background(theme.surface)
                .background_inset(1)
                .corner_radius(3)])
            .width(6)
            .height(6)
            .background(theme.selection)
            .corner_radius(3),
        );
    }
    cells.push(
        label("month-title", item.label.as_ref())
            .control_style(style)
            .height(18),
    );
    row(cells).gap(8).center_items().padding_xy(8, 0)
}

pub(super) fn day_dialog(
    bounds: Rect,
    title: String,
    list: View<Action>,
    count: usize,
) -> Dialog<Action> {
    let width = (bounds.width - 24.).clamp(0., 448.);
    let height = (bounds.height - 24.).clamp(
        0.,
        92. + 34. * f64::from(u16::try_from(count.min(14)).expect("visible agenda rows")),
    );
    let close = edit(Edit::Cancel);
    Dialog {
        bounds: frame(
            (bounds.width - width) * 0.5,
            (bounds.height - height) * 0.5,
            width,
            height,
        ),
        body: column([
            row([
                heading("month-list-heading", "Calendar day"),
                button("grid-events-close", "×", close.clone())
                    .control_style(ControlStyle {
                        accessibility_label: Some("Close".into()),
                        ..Default::default()
                    })
                    .width(32),
            ])
            .height(32),
            label("grid-events-title", title)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .height(20),
            list,
        ])
        .padding(12)
        .gap(8)
        .background(appearance::theme().surface)
        .corner_radius(16),
        dismiss: close,
    }
}
