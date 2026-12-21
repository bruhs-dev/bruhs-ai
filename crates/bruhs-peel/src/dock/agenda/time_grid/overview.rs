use super::*;

type DayOrder<'a> = (bool, bool, Option<DateTime>, &'a str, &'a str);

const LIST: Key = "calendar-grid-events";
const DAYS: [[Key; 2]; 7] = [
    ["all-day-0-0", "all-day-0-1"],
    ["all-day-1-0", "all-day-1-1"],
    ["all-day-2-0", "all-day-2-1"],
    ["all-day-3-0", "all-day-3-1"],
    ["all-day-4-0", "all-day-4-1"],
    ["all-day-5-0", "all-day-5-1"],
    ["all-day-6-0", "all-day-6-1"],
];

pub(super) struct Entry {
    pub(super) id: u64,
    label: Arc<str>,
    provider: bool,
    task: bool,
    color: Option<String>,
    pub(super) binding: peel::ButtonBinding,
}

fn event_label(title: &str, provider: bool, when: &str) -> String {
    if provider {
        format!("Open Google event {title}, read only, {when}")
    } else {
        format!("Open event {title}, {when}")
    }
}

fn block_style(ink: Rgb, label: String, size: u16) -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            size,
            foreground: Some(ink),
            ..appearance::small_action()
        },
        leading: true,
        text_padding: Some((6, 0)),
        accessibility_label: Some(label),
        ..Default::default()
    }
}

impl Block {
    pub(super) fn button(&self, key: Key, visible_height: f64) -> View<Action> {
        let time = when(self.start, self.end);
        let date = self.start.format("%a, %b %-d");
        let name = event_label(&self.title, !self.movable, &format!("{date}, {time}"));
        let ink = card::color(self.color.as_deref());
        let window = appearance::theme().window;
        let title = Rgb::from_hex(appearance::prose().palette.text[0]);
        let mut hints = block_style(title, name, 12);
        hints.text_padding = Some((9, 0));
        if visible_height >= 34. {
            hints.button_subtitle = Some((
                time,
                TextStyle {
                    size: 11,
                    foreground: Some(appearance::overlay(window, title, 72)),
                    ..appearance::small_label()
                },
            ));
        }
        button(
            key,
            &*self.title,
            edit(Edit::Block(self.id, key, self.binding.clone())),
        )
        .button_binding(&self.binding)
        .control_style(hints)
        .background(appearance::overlay(window, ink, 30))
        .background_inset(1)
        .corner_radius(7)
    }

    pub(super) fn accent(&self, button: View<Action>) -> View<Action> {
        let ink = card::color(self.color.as_deref());
        let edge = appearance::overlay(appearance::theme().window, ink, 42);
        let stripe = row([spacer().width(3).background(ink).corner_radius(2), spacer()])
            .gap(0)
            .padding_xy(1, 2);
        peel::overlay(button, stripe)
            .background(edge)
            .corner_radius(8)
    }
}

impl Entry {
    fn chip(&self, key: Key, date: Date) -> View<Action> {
        let ink = if self.task {
            Rgb::from_hex(appearance::prose().palette.text[1])
        } else {
            card::color(self.color.as_deref())
        };
        let label = if self.task {
            format!("Open task {}, due {date}", self.label)
        } else {
            event_label(&self.label, self.provider, &format!("{date}, all day"))
        };
        button(
            key,
            &*self.label,
            edit(Edit::Block(self.id, key, self.binding.clone())),
        )
        .button_binding(&self.binding)
        .control_style(block_style(ink, label, 11))
        .background(appearance::overlay(appearance::theme().window, ink, 15))
        .corner_radius(5)
    }
}

impl Agenda {
    pub(super) fn all_day_headers(
        &self,
        first: Date,
        len: i64,
        tasks: &[Arc<Task>],
    ) -> Vec<Vec<Entry>> {
        let mut headers: Vec<Vec<Entry>> = (0..len).map(|_| vec![]).collect();
        for (target, item) in self.targets.iter().zip(self.rows.items()) {
            let (start, end, color) = match *target {
                Target::Task(id) => {
                    let Some(due) = usize::try_from(id)
                        .ok()
                        .and_then(|i| tasks.get(i))
                        .and_then(|t| t.due_date.as_ref())
                        .and_then(|s| Date::parse(s, "%Y-%m-%d").ok())
                    else {
                        continue;
                    };
                    (
                        cal::at_hour(due, 0),
                        cal::at_hour(due, 0) + Span::days(1),
                        None,
                    )
                }
                Target::Note(_) => continue,
                Target::Event(_) | Target::Provider(_) => {
                    let event = match *target {
                        Target::Event(i) => &self.events[i],
                        Target::Provider(i) => &self.provider[i],
                        _ => unreachable!(),
                    };
                    if !event.all_day {
                        continue;
                    }
                    let Some((start, end)) = times(event) else {
                        continue;
                    };
                    (start, end, event.color.clone())
                }
            };
            for (day, items) in (0..len).zip(&mut headers) {
                let midnight = cal::at_hour(first + Span::days(day), 0);
                if start < midnight + Span::days(1) && end > midnight {
                    items.push(Entry {
                        id: item.id,
                        label: item.label.clone(),
                        provider: matches!(target, Target::Provider(_)),
                        task: matches!(target, Target::Task(_)),
                        color: color.clone(),
                        binding: Default::default(),
                    });
                }
            }
        }
        for items in &mut headers {
            items.sort_by_cached_key(|e| self.record_order(e.id));
        }
        headers
    }

    pub(super) fn record_order(&self, id: u64) -> Option<DayOrder<'_>> {
        let target = self
            .targets
            .get(usize::try_from(id.checked_sub(self.first_key)?).ok()?)?;
        let event = match *target {
            Target::Provider(i) => &self.provider[i],
            Target::Event(i) => &self.events[i],
            Target::Task(_) => return Some((true, false, None, "", "")),
            Target::Note(_) => return None,
        };
        Some((
            false,
            !event.all_day,
            times(event).map(|(start, _)| start),
            &event.title,
            &event.id,
        ))
    }

    pub(super) fn cache_overflow(&self, schedule: &mut Schedule, first: Date) {
        for (day, items) in schedule
            .headers
            .iter()
            .enumerate()
            .filter(|(_, items)| items.len() > 2)
        {
            let ids = items.iter().map(|e| e.id).chain(
                schedule
                    .events
                    .iter()
                    .filter(|b| b.day == day)
                    .map(|b| b.id),
            );
            let mut records = ids
                .filter_map(|id| self.rows.position(id).map(|i| self.rows.items()[i].clone()))
                .collect::<Vec<_>>();
            records.sort_by_cached_key(|r| self.record_order(r.id));
            let rows = Self::grid_cells(Rows::new(records).expect("One item per day"));
            let date = first + Span::days(i64::try_from(day).expect("week index"));
            schedule.overflow.push((DAYS[day][1], date, rows));
        }
    }

    pub(super) fn all_day_row(&self, days: &[Date], edge: Rgb) -> Option<View<Action>> {
        let count = self.blocks.headers.iter().map(Vec::len).max()?.min(2);
        if count == 0 {
            return None;
        }
        let bg = appearance::theme().window;
        let mut columns = vec![label("calendar-all-day-label", "all day")
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 11,
                    ..appearance::small_label()
                },
                centered: true,
                ..Default::default()
            })
            .width(AXIS)
            .background(bg)];
        for (day, ((items, keys), &date)) in
            self.blocks.headers.iter().zip(DAYS).zip(days).enumerate()
        {
            let mut cells = vec![];
            for (index, (&key, item)) in keys.iter().zip(items).enumerate() {
                let cell = if index == 1 && items.len() > 2 {
                    button(
                        key,
                        format!("+{} more", items.len() - 1),
                        edit(Edit::GridList(key)),
                    )
                    .control_style(ControlStyle {
                        text: appearance::small_action(),
                        accessibility_label: Some(format!(
                            "Show {} records on {}",
                            self.counts[day],
                            date.format("%A, %B %-d")
                        )),
                        ..Default::default()
                    })
                } else {
                    item.chip(key, date)
                };
                cells.push(cell.height(20));
            }
            if cells.len() < count {
                cells.push(spacer());
            }
            columns.push(column(cells).gap(2).padding(3).background(bg));
        }
        Some(
            row(columns)
                .gap(1)
                .height(if count > 1 { 48 } else { 26 })
                .background(edge),
        )
    }

    pub(super) fn grid_opener(&self) -> View<Action> {
        let week = cal::calendar_week_number(self.anchor);
        button(LIST, format!("W{week} ▾"), edit(Edit::GridList(LIST)))
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 11,
                    ..appearance::small_action()
                },
                accessibility_label: Some("Events and tasks".to_string()),
                ..Default::default()
            })
            .width(AXIS)
            .background(appearance::theme().window)
    }

    pub(super) fn set_grid_cells(&mut self) {
        self.rows = Self::grid_cells(self.rows.clone());
    }

    fn grid_cells(rows: Rows) -> Rows {
        rows.with_cells(56, |item, theme| {
            let mut title =
                vec![
                    label("grid-event-name", item.label.as_ref()).control_style(ControlStyle {
                        text: theme.body,
                        truncate_tail: true,
                        ..Default::default()
                    }),
                ];
            if let Some(tag) = item.trailing.as_deref() {
                title.push(
                    label("grid-event-kind", tag)
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            trailing: true,
                            ..Default::default()
                        })
                        .width(82),
                );
            }
            column([
                row(title).gap(4).height(20),
                label(
                    "grid-event-date",
                    item.detail.as_deref().unwrap_or_default(),
                )
                .control_style(ControlStyle {
                    text: theme.secondary,
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(19),
            ])
            .gap(3)
            .padding_xy(10, 7)
        })
    }

    fn visible_grid_rows(&self) -> (Option<Date>, &Rows) {
        if let Some((date, rows)) = self
            .grid_list
            .and_then(|key| self.blocks.month.list(key, self))
        {
            return (Some(date), rows);
        }
        self.blocks
            .overflow
            .iter()
            .find(|(key, _, _)| Some(*key) == self.grid_list)
            .map_or((None, &self.rows), |(_, date, rows)| (Some(*date), rows))
    }

    pub(in crate::dock::agenda) fn grid_dialog(&self, bounds: Rect) -> Dialog<Action> {
        let (date, rows) = self.visible_grid_rows();
        let title = date.map_or_else(
            || "Events and tasks".to_string(),
            |d| d.format("%A, %B %-d").to_string(),
        );
        let name = if self.mode == Mode::Month {
            "Calendar day"
        } else {
            "Events and tasks"
        };
        let mut list = list_box("agenda-list", name, rows.clone(), |id| edit(Edit::Open(id)));
        if let Some(first) = rows.items().first() {
            list = list.initial_selection(first.id);
        }
        if self.mode == Mode::Month && date.is_some() {
            return month::day_dialog(bounds, title, list, rows.items().len());
        }
        let width = (bounds.width - 24.).clamp(0., 530.);
        let height = (bounds.height - 24.).clamp(0., 490.);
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
                    heading("grid-events-title", title),
                    button("grid-events-close", "Close", close.clone()).width(65),
                ])
                .height(32),
                list,
            ])
            .padding(12)
            .gap(8)
            .background(appearance::theme().surface)
            .corner_radius(12),
            dismiss: close,
        }
    }
}

impl Sidebar {
    pub(in crate::dock::agenda) fn grid_command(&mut self, cmd: Edit, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        match cmd {
            Edit::MonthCreate(date, key) if self.dock.page == Page::Calendar => {
                a.create_on_date(date, key, cx)
            }
            Edit::GridList(key)
                if self.dock.page == Page::Calendar
                    && !a.editing()
                    && !a.drawer
                    && (a.mode != Mode::Month || a.blocks.month.list(key, a).is_some())
                    && !a.rows.items().is_empty() =>
            {
                a.grid_list = Some(key);
                cx.focus("agenda-list");
            }
            Edit::Cancel => {
                let key = a.grid_list.take().unwrap_or(LIST);
                cx.focus_first_available(vec![
                    key,
                    Agenda::month_date_origin(key).unwrap_or(LIST),
                    "agenda-list",
                    "agenda-new",
                ]);
            }
            Edit::Open(id) if a.visible_grid_rows().1.position(id).is_some() => {
                let origin = a.grid_list.take();
                self.open_agenda_row(id, None, false, cx);
                if self.dock.agenda.form.is_some() {
                    self.dock.agenda.grid_return = origin;
                }
            }
            _ => {}
        }
    }
}
