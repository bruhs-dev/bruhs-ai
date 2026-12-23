use super::*;
use bruhs_models::calendar::{assign_lanes, HOUR_PX_DEFAULT};
use bruhs_ui::clock_format;
use peel::{input, vertical_viewport, Rgb, TextStyle};

const HOUR: f64 = HOUR_PX_DEFAULT as f64;
const AXIS: u16 = 56;
const HEADERS: [Key; 7] = [
    "calendar-day-header-0",
    "calendar-day-header-1",
    "calendar-day-header-2",
    "calendar-day-header-3",
    "calendar-day-header-4",
    "calendar-day-header-5",
    "calendar-day-header-6",
];

macro_rules! hours {
    ($prefix:literal; $($n:literal),*) => {
        [$(concat!($prefix, $n)),*]
    };
    ($prefix:literal) => {
        hours!($prefix; 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23)
    };
}
const LABELS: [Key; 24] = hours!("hour-");
const SLOTS: [[Key; 24]; 7] = [
    hours!("slot-0-"),
    hours!("slot-1-"),
    hours!("slot-2-"),
    hours!("slot-3-"),
    hours!("slot-4-"),
    hours!("slot-5-"),
    hours!("slot-6-"),
];
const BLOCKS: [[Key; 24]; 7] = [
    hours!("block-0-"),
    hours!("block-1-"),
    hours!("block-2-"),
    hours!("block-3-"),
    hours!("block-4-"),
    hours!("block-5-"),
    hours!("block-6-"),
];

fn when(start: DateTime, end: DateTime) -> String {
    let fmt = clock_format::pattern();
    format!("{} – {}", start.format(fmt), end.format(fmt))
}

impl EventForm {
    pub(super) fn quick_dialog(
        &self,
        bounds: Rect,
        anchor: Rect,
        error: Option<&str>,
    ) -> Dialog<Action> {
        let start = cal::parse_event_form_datetime(&self.start).expect("slot start");
        let end = cal::parse_event_form_datetime(&self.end).expect("slot end");
        let theme = appearance::theme();
        let mut fields = vec![
            input("agenda-title", "Event title", &self.event.title, |s| {
                edit(Edit::Title(s))
            })
            .on_submit(edit(Edit::Save))
            .on_cancel(edit(Edit::Cancel))
            .height(34),
            label(
                "calendar-composer-when",
                format!("{}, {}", start.format("%a, %b %-d"), when(start, end)),
            )
            .control_style(ControlStyle {
                text: appearance::small_label(),
                ..Default::default()
            })
            .height(24),
        ];
        if let Some(message) = error {
            fields.push(label("agenda-error", message).height(42));
        }
        let enabled = !self.event.title.trim().is_empty();
        fields.push(
            row([
                button(
                    "calendar-composer-more",
                    "More options",
                    edit(Edit::MoreOptions),
                )
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    ..Default::default()
                })
                .width(120),
                spacer(),
                button("agenda-save", "Create", edit(Edit::Save))
                    .enabled(enabled)
                    .background(theme.selection)
                    .corner_radius(7)
                    .width(80),
            ])
            .height(32)
            .gap(4),
        );
        let mut card = anchor.popover_below(
            bounds,
            (288., if error.is_some() { 186. } else { 136. }),
            6.,
            8.,
        );
        let right = anchor.x + anchor.width + 6.;
        let left = anchor.x - card.width - 6.;
        if right + card.width + 8. <= bounds.width || left >= 8. {
            card.x = if right + card.width + 8. <= bounds.width {
                right
            } else {
                left
            };
            card.y = anchor.y.min((bounds.height - card.height - 8.).max(0.));
        }
        Dialog {
            bounds: card,
            body: column(fields)
                .padding(12)
                .gap(8)
                .background(theme.surface)
                .corner_radius(12),
            dismiss: edit(Edit::Cancel),
        }
    }
}

#[derive(Default)]
pub(super) struct Schedule {
    events: Vec<Block>,
    gaps: Vec<[(f64, f64); 24]>,
}

fn free_hours(blocks: &[Block]) -> [(f64, f64); 24] {
    let mut gaps = [(0., 0.); 24];
    let mut hour = 0;
    let mut cursor: f64 = 0.;
    let end = 24. * HOUR;
    for (start, stop) in blocks
        .iter()
        .map(|b| (b.top, b.top + b.height))
        .chain([(end, end)])
    {
        while cursor < start && hour < gaps.len() {
            let limit = count(hour + 1) * HOUR;
            let height = start.min(limit) - cursor;
            if height > gaps[hour].1 {
                gaps[hour] = (cursor, height);
            }
            if start < limit {
                break;
            }
            cursor = cursor.max(limit);
            hour += 1;
        }
        cursor = cursor.max(stop);
    }
    gaps
}

struct Block {
    day: usize,
    lane: usize,
    lanes: usize,
    top: f64,
    height: f64,
    movable: bool,
    title: Arc<str>,
    start: DateTime,
    end: DateTime,
    id: u64,
    binding: peel::ButtonBinding,
}

fn points(seconds: i64) -> f64 {
    f64::from(i32::try_from(seconds).expect("one civil day")) * HOUR / 3600.
}

impl Agenda {
    pub(super) fn rebuild_blocks(&mut self, meetings: bool) {
        self.blocks = Arc::default();
        if meetings || self.mode == Mode::Month {
            return;
        }
        let (first, len) = self.range();
        let mut days: Vec<Vec<_>> = (0..len).map(|_| vec![]).collect();
        for (target, item) in self.targets.iter().zip(self.rows.items()) {
            let event = match *target {
                Target::Event(i) => &self.events[i],
                Target::Provider(i) => &self.provider[i],
                Target::Task(_) | Target::Note(_) => continue,
            };
            if event.all_day {
                continue;
            }
            let Some((start, end)) = times(event) else {
                continue;
            };
            for (day, records) in (0..len).zip(&mut days) {
                let midnight = cal::at_hour(first + Span::days(day), 0);
                let from = start.max(midnight);
                let to = end.min(midnight + Span::days(1));
                if to > from {
                    records.push((
                        item,
                        start,
                        end,
                        (from - midnight).num_seconds(),
                        (to - midnight).num_seconds(),
                        matches!(target, Target::Event(_)),
                    ));
                }
            }
        }
        let mut schedule = Schedule::default();
        for (day, records) in days.into_iter().enumerate() {
            let spans: Vec<_> = records.iter().map(|r| (r.3, r.4)).collect();
            let layout = assign_lanes(&spans);
            let first = schedule.events.len();
            for position in layout.placements {
                let (item, start, end, from, to, movable) = records[position.index];
                schedule.events.push(Block {
                    day,
                    lane: position.lane,
                    lanes: layout.lanes,
                    top: points(from),
                    height: points(to - from).max(HOUR / 2.),
                    movable,
                    title: item.label.clone(),
                    start,
                    end,
                    id: item.id,
                    binding: Default::default(),
                });
            }
            schedule.gaps.push(free_hours(&schedule.events[first..]));
        }
        self.blocks = Arc::new(schedule);
    }

    pub(super) fn time_grid(&self) -> View<Action> {
        let now = wall(self.planning_now().as_millis()).unwrap_or_else(cal::now);
        let offset = self
            .time_offset
            .unwrap_or_else(|| f64::from(now.hour().saturating_sub(2)) * HOUR);
        let (first, count) = self.range();
        let days: Vec<_> = (0..count).map(|n| first + Span::days(n)).collect();
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let edge = appearance::overlay(theme.window, Rgb::from_hex(palette.surface[2]), 30);
        let rule = appearance::overlay(theme.window, Rgb::from_hex(palette.surface[2]), 40);
        let week = column([label(
            "calendar-week-number",
            format!("W{}", cal::calendar_week_number(self.anchor)),
        )
        .control_style(ControlStyle {
            text: TextStyle {
                size: 11,
                foreground: Some(Rgb::from_hex(palette.text[4])),
                ..appearance::small_label()
            },
            centered: true,
            line_height: Some(31.),
            ..Default::default()
        })
        .height(31)])
        .width(AXIS)
        .background(theme.window);
        let mut header = vec![week];
        for (&date, key) in days.iter().zip(HEADERS) {
            let color = if date == now.date() {
                palette.accent[2]
            } else {
                palette.text[4]
            };
            header.push(
                button(
                    key,
                    date.format("%a %-d").to_string(),
                    edit(Edit::Date(date)),
                )
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 13,
                        foreground: Some(Rgb::from_hex(color)),
                        ..appearance::small_action()
                    },
                    ..Default::default()
                })
                .background(theme.window),
            );
        }
        let grid = Grid {
            days,
            now,
            blocks: self.blocks.clone(),
            binding: self.grid_binding.clone(),
            edge,
            rule,
        };
        let mut viewport = vertical_viewport(
            24. * HOUR,
            offset,
            |offset| edit(Edit::ScrollTime(offset)),
            move |visible| grid.place(visible),
        )
        .vertical_scrollbar(
            "calendar-time-scroll",
            "Scroll calendar hours",
            &self.grid_binding,
            Rgb::from_hex(palette.text[4]),
            Rgb::from_hex(palette.text[3]),
        );
        if !self.blocks.events.is_empty() {
            let blocks = self.blocks.clone();
            viewport = viewport.accept_drop(EVENT_GROUP, move |drop| {
                event_preview(drop, first, count, &blocks, theme.selection)
            });
        }
        if !self.rail_hidden && !self.drawer {
            let estimates = self.rail.estimates();
            if !estimates.is_empty() {
                viewport = viewport.accept_drop(scheduling::TASK_GROUP, move |drop| {
                    let id = usize::try_from(drop.id).ok()?;
                    let &(_, minutes) = estimates.iter().find(|(i, _)| *i == id)?;
                    focus_preview(drop, first, count, id, minutes, theme.selection)
                });
            }
        }
        if let Some(hour) = self.reveal_hour {
            let y = f64::from(hour) * HOUR;
            viewport = viewport.reveal_vertical(y..y + HOUR);
        }
        column([
            row(header).height(31).gap(1).background(edge),
            viewport.background(theme.window),
        ])
        .gap(1)
        .background(rule)
    }
}

const EVENT_GROUP: Key = "calendar-block";
const RESIZE_EDGE: f64 = 6.;

fn column_at(drop: peel::ViewportDrop, first: Date, days: i64) -> Option<(Date, f64, f64)> {
    let axis = f64::from(AXIS);
    let width = (drop.width - axis) / f64::from(u16::try_from(days).ok()?);
    if width <= 4. || drop.x < axis || !(0.0..24. * HOUR).contains(&drop.y) {
        return None;
    }
    let day =
        (0..days).find(|d| drop.x < axis + width * count(usize::try_from(*d + 1).expect("day")))?;
    let left = axis + width * count(usize::try_from(day).ok()?) + 2.;
    Some((first + Span::days(day), left, width - 4.))
}

fn event_preview(
    drop: peel::ViewportDrop,
    first: Date,
    days: i64,
    blocks: &Schedule,
    color: Rgb,
) -> Option<peel::DropPreview<Action>> {
    let b = blocks.events.get(usize::try_from(drop.id).ok()?)?;
    let (date, left, width) = column_at(drop, first, days)?;
    let midnight = cal::at_hour(date, 0);
    let tomorrow = midnight + Span::days(1);
    let grab = drop.press_y - b.top;
    let resize = grab >= b.height - 1. - RESIZE_EDGE;
    let y = if resize {
        drop.y
    } else {
        (drop.y - grab).max(0.)
    };
    #[expect(clippy::cast_possible_truncation, reason = "At most 96 quarter hours")]
    let snapped = (y * 4. / HOUR).round() as i64 * 900;
    let (start, end) = if resize {
        let end = (midnight + Span::seconds(snapped))
            .max(b.start + Span::minutes(15))
            .min(tomorrow);
        (b.start, end)
    } else {
        let duration = (b.end - b.start).num_seconds();
        let offset = snapped.min((86400 - duration).max(0));
        let start = midnight + Span::seconds(offset);
        (start, start + Span::seconds(duration))
    };
    let from = start.max(midnight);
    let to = end.min(tomorrow);
    if to <= from || (start, end) == (b.start, b.end) {
        return None;
    }
    Some(peel::DropPreview {
        bounds: frame(
            left,
            points((from - midnight).num_seconds()),
            width,
            points((to - from).num_seconds()),
        ),
        color,
        action: edit(Edit::Retime(b.id, start, end, drop.offset)),
    })
}

fn focus_preview(
    drop: peel::ViewportDrop,
    first: Date,
    days: i64,
    id: usize,
    minutes: u16,
    color: Rgb,
) -> Option<peel::DropPreview<Action>> {
    let (date, left, width) = column_at(drop, first, days)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Bounded to the 96 quarter hours of one day"
    )]
    let quarter = (drop.y * 4. / HOUR).floor() as i64;
    let duration = i64::from(minutes.min(1440));
    let start = (quarter * 15).min(1440 - duration);
    let bounds = frame(left, points(start * 60), width, points(duration * 60));
    let action = edit(Edit::DropTask(
        id,
        cal::at_hour(date, 0) + Span::minutes(start),
        drop.offset,
    ));
    Some(peel::DropPreview {
        bounds,
        color,
        action,
    })
}

struct Grid {
    days: Vec<Date>,
    now: DateTime,
    blocks: Arc<Schedule>,
    binding: peel::ButtonBinding,
    edge: Rgb,
    rule: Rgb,
}

type Contents = Vec<(Rect, View<Action>)>;
fn frame(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("visible item count"))
}

impl Grid {
    fn place(self, visible: Rect) -> Contents {
        let mut items = vec![];
        let axis = f64::from(AXIS);
        let width = (visible.width - axis) / count(self.days.len());
        let bottom = visible.y + visible.height;
        let palette = appearance::prose().palette;
        let accent = Rgb::from_hex(palette.accent[4]);
        let theme = appearance::theme();
        let today = self.days.iter().position(|&d| d == self.now.date());
        let now = points((self.now - cal::at_hour(self.now.date(), 0)).num_seconds());
        let clock = clock_format::uses_24_hours();
        let formats: Vec<_> = self
            .days
            .iter()
            .map(|date| date.format("%A, %B %-d, %Y").to_string())
            .collect();
        for (index, key) in LABELS.into_iter().enumerate() {
            let y = count(index) * HOUR;
            if y >= bottom || y + HOUR <= visible.y {
                continue;
            }
            items.push((
                frame(0., y + HOUR - 1., axis - 1., 1.),
                spacer().background(self.rule),
            ));
            items.push((
                frame(axis, y + HOUR - 2., visible.width - axis, 1.),
                spacer().background(self.edge),
            ));
            let hour = u32::try_from(index).expect("hour");
            let time = cal::at_hour(self.days[0], hour);
            let title = time
                .format(if clock { "%H:00" } else { "%-I %p" })
                .to_string();
            if today.is_none() || now + 9. <= y + 2. || now - 9. >= y + 15. {
                items.push((
                    frame(4., y + 5., axis - 6., 18.),
                    label(key, &title).control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    }),
                ));
            }
            for (day, &date) in self.days.iter().enumerate() {
                let x = axis + count(day) * width;
                let free = self.blocks.gaps[day][index];
                if free.1 >= 4. && width > 2. {
                    let start = cal::at_hour(date, hour);
                    let slot = button(
                        SLOTS[day][index],
                        "",
                        edit(Edit::Slot(start, start + Span::hours(1), visible.y)),
                    )
                    .button_binding(&self.binding)
                    .select_vertical(HOUR / 4., 96, theme.selection, move |slots| {
                        let at = |n| cal::at_hour(date, 0) + Span::minutes(i64::from(n) * 15);
                        edit(Edit::Slot(at(slots.start), at(slots.end), visible.y))
                    })
                    .control_style(ControlStyle {
                        accessibility_label: Some(format!(
                            "Create event on {} at {title}",
                            formats[day]
                        )),
                        ..Default::default()
                    });
                    items.push((frame(x + 1., free.0, width - 1., free.1 - 1.), slot));
                }
            }
        }
        items.push((
            frame(axis - 1., 0., 1., 24. * HOUR),
            spacer().background(self.edge),
        ));
        for day in 0..self.days.len() {
            items.push((
                frame(axis + count(day) * width, 0., 1., 24. * HOUR),
                spacer().background(self.edge),
            ));
        }
        if let Some(day) = today {
            let x = axis + count(day) * width;
            items.push((frame(x, now, width, 1.), spacer().background(accent)));
            items.push((
                frame(x - 4., now - 4., 8., 8.),
                spacer().background(accent).corner_radius(4),
            ));
            let text = self
                .now
                .format(if clock { "%H:%M" } else { "%-I:%M" })
                .to_string();
            items.push((
                frame(2., now - 9., axis - 6., 18.),
                label("calendar-now", text)
                    .control_style(ControlStyle {
                        centered: true,
                        text: TextStyle {
                            foreground: Some(theme.window),
                            ..appearance::small_action()
                        },
                        ..Default::default()
                    })
                    .background(accent)
                    .corner_radius(4),
            ));
        }
        for ((index, b), key) in self
            .blocks
            .events
            .iter()
            .enumerate()
            .filter(|(_, b)| b.top < bottom && b.top + b.height > visible.y)
            .zip(BLOCKS.into_iter().flatten())
        {
            let lane = width / count(b.lanes);
            let x = axis + count(b.day) * width + count(b.lane) * lane;
            let slot = button(key, &*b.title, edit(Edit::Block(b.id, key)))
                .button_binding(&b.binding)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(palette.accent[2])),
                        ..appearance::small_action()
                    },
                    leading: true,
                    accessibility_label: Some(format!("{}, {}", b.title, when(b.start, b.end))),
                    ..Default::default()
                })
                .background(theme.selection)
                .corner_radius(7);
            let slot = if b.movable {
                slot.drag_to_viewport(EVENT_GROUP, index as u64)
            } else {
                slot
            };
            items.push((frame(x + 2., b.top, lane - 4., b.height - 1.), slot));
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session};

    #[test]
    fn agenda_narrow_day_lists_events_then_tasks_and_restores_the_grid() {
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 12).unwrap();
        let a = &mut model.dock.agenda;
        a.anchor = date;
        a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 10))).unwrap());
        for (name, hour) in [("Review", 10), ("Brief", 10), ("Offsite", 0)] {
            let mut f = EventForm::at(cal::at_hour(date, hour));
            f.event.title = name.into();
            f.event.all_day = hour == 0;
            Arc::make_mut(&mut a.events).push(f.prepare().unwrap().0);
        }
        let task: Task = serde_json::from_value(serde_json::json!({
            "id":"due","title":"Follow up","status":"todo","priority":"medium",
            "due_date":"2026-05-12","updated_at":0
        }))
        .unwrap();
        model.dock.board.items = Arc::new(vec![Arc::new(task)]);
        let mut ui = Session::new(model, 640., 480.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-day", Input::Activate));
        assert!(
            ui.node("calendar-day-header-0").is_none(),
            "narrow Day should show the agenda instead of the hourly grid"
        );
        assert_eq!(
            ui.node("calendar-day-date").unwrap().control.name(),
            "Tuesday, May 12"
        );
        assert!(ui.node("agenda-list").unwrap().bounds.height > 100.);
        let rows = ui.model().dock.agenda.rows.items();
        let names: Vec<_> = rows.iter().map(|item| item.label.as_ref()).collect();
        assert_eq!(names, ["Offsite", "Brief", "Review", "Follow up"]);
        assert!(ui.input("agenda-list", Input::Open(rows[1].id)));
        let Some(Form::Event(form)) = &ui.model().dock.agenda.form else {
            panic!("event editor")
        };
        assert_eq!(form.event.title, "Brief");
        assert!(ui.input("agenda-cancel", Input::Activate));
        assert!(ui.input("calendar-next", Input::Activate));
        assert_eq!(
            ui.node("agenda-empty").unwrap().control.name(),
            "No events or tasks for this day."
        );
        assert!(ui.input("calendar-prev", Input::Activate));
        ui.resize(768., 640.);
        assert!(ui.node("calendar-day-header-0").is_some());
        assert!(ui.node("calendar-day-date").is_none());
        let wide = ui.model().dock.agenda.rows.items();
        assert_eq!(&*wide[0].label, "Offsite");
        assert_eq!(&*wide[1].label, "Follow up");
        let old_key = wide[1].id;
        ui.resize(767., 640.);
        assert!(!ui.input("agenda-list", Input::Open(old_key)));
        assert_eq!(&*ui.model().dock.agenda.rows.items()[1].label, "Brief");
        assert!(ui.node("calendar-day-header-0").is_none());
        assert!(ui.input("calendar-week", Input::Activate));
        assert!(ui.node("calendar-day-header-6").is_some());
    }

    #[test]
    fn agenda_scrollbar_drag_reaches_midnight_without_drafting_an_event() {
        use peel::ViewportPointer::*;
        let mut ui = empty_day();
        let header = ui.node("calendar-day-header-0").unwrap().bounds;
        let last = ui.node("slot-0-23").unwrap().bounds;
        let x = header.x + header.width - 8.;
        let start = last.y + last.height - 7.;
        let top = header.y + header.height + 9.;
        assert!(ui.node("slot-0-0").is_none());
        assert!(ui.viewport_pointer(Press(x, start)));
        assert!(ui.viewport_pointer(Move(x, top)));
        assert!(
            ui.node("slot-0-0").is_some(),
            "scrollbar drag did not reveal midnight"
        );
        assert!(ui.viewport_pointer(Release(x, top)));
        assert!(!ui.model().dock.agenda.editing());
        assert!(ui.viewport_pointer(Press(x, top)));
        assert!(ui.viewport_pointer(Move(x, start)));
        assert!(ui.viewport_pointer(Release(x, start)));
        assert_eq!(ui.node("slot-0-23").unwrap().bounds, last);
        assert!(!ui.model().dock.agenda.editing());
    }

    fn empty_day() -> Session<Sidebar> {
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 12).unwrap();
        model.dock.agenda.anchor = date;
        model.dock.agenda.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 22))).unwrap());
        let mut ui = Session::new(model, 1280., 800.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-day", Input::Activate));
        ui
    }

    fn review_week(start_minute: i64, minutes: i64, provider: bool) -> Session<Sidebar> {
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 4).unwrap();
        let a = &mut model.dock.agenda;
        a.anchor = date;
        a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 10))).unwrap());
        let start = cal::at_hour(date, 0) + Span::minutes(start_minute);
        let mut form = EventForm::at(start);
        form.event.title = "Review".into();
        form.end = cal::format_event_form_datetime(start + Span::minutes(minutes));
        let record = form.prepare().unwrap().0;
        if provider {
            a.provider = vec![record];
        } else {
            a.events = Arc::new(vec![record]);
        }
        let mut ui = Session::new(model, 1280., 1000.);
        ui.input("apps", Input::Activate);
        ui.input("apps-list", Input::Open(2));
        ui.input("calendar-week", Input::Activate);
        ui
    }

    #[test]
    fn agenda_block_move_matches_gpui_snap_and_duration() {
        use peel::ViewportPointer::*;
        for minutes in [90, 10] {
            let mut ui = review_week(9 * 60, minutes, false);
            let original = ui.model().dock.agenda.events[0].clone();
            let b = ui.node("block-0-0").unwrap().bounds;
            let t = ui.node("slot-2-13").expect("Tuesday at one").bounds;
            let x = t.x + t.width / 2.;
            let y = t.y + 0.18 * HOUR + 8.;
            let press = Press(b.x + 8., b.y + 8.);
            assert!(ui.viewport_pointer(press), "local event must start a drag");
            assert!(ui.viewport_pointer(Move(x, y)));
            assert_eq!(ui.backgrounds().last().unwrap().bounds.y, t.y + HOUR / 4.);
            assert!(ui.viewport_pointer(Cancel));
            assert_eq!(times(&ui.model().dock.agenda.events[0]), times(&original));
            assert!(ui.viewport_pointer(press));
            assert!(ui.viewport_pointer(Move(x, y)));
            assert!(ui.viewport_pointer(Release(x, y)));
            let start = cal::at_hour(Date::new(2026, 5, 5).unwrap(), 13) + Span::minutes(15);
            let saved = &ui.model().dock.agenda.events[0];
            assert_eq!(times(saved), Some((start, start + Span::minutes(minutes))));
            assert_eq!(saved.id, original.id);
            assert_eq!(saved.title, original.title);
        }
    }

    #[test]
    fn agenda_block_resize_matches_gpui_minimum_and_click_still_opens() {
        use peel::ViewportPointer::*;
        let mut ui = review_week(9 * 60, 60, false);
        let b = ui.node("block-0-0").unwrap().bounds;
        let x = b.x + 10.;
        let y = b.y + 0.05 * HOUR;
        assert!(
            ui.viewport_pointer(Press(x, b.y + b.height - 3.)),
            "missing resize edge"
        );
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        let start = cal::at_hour(Date::new(2026, 5, 4).unwrap(), 9);
        assert_eq!(
            times(&ui.model().dock.agenda.events[0]),
            Some((start, start + Span::minutes(15)))
        );
        assert!(ui.viewport_pointer(Press(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        assert!(
            matches!(&ui.model().dock.agenda.form, Some(Form::Event(f)) if f.event.title == "Review")
        );
    }

    #[test]
    fn agenda_block_provider_is_read_only_including_the_lower_edge() {
        let mut ui = review_week(9 * 60, 60, true);
        let b = ui.node("block-0-0").unwrap().bounds;
        for y in [b.y + 8., b.y + b.height - 3.] {
            assert!(!ui.viewport_pointer(peel::ViewportPointer::Press(b.x + 8., y)));
        }
        assert!(ui.input("block-0-0", Input::Activate));
        assert!(matches!(&ui.model().dock.agenda.form, Some(Form::Event(f)) if f.read_only));
    }

    #[test]
    fn agenda_block_move_clamps_overnight_duration_to_midnight() {
        use peel::ViewportPointer::*;
        let mut ui = review_week(22 * 60 + 30, 150, false);
        ui.resize(1280., 1600.);
        let b = ui.node("block-0-0").unwrap().bounds;
        let t = ui.node("slot-3-23").expect("Wednesday at eleven").bounds;
        let x = t.x + 8.;
        let y = t.y + 0.75 * HOUR;
        assert!(ui.viewport_pointer(Press(b.x + 8., b.y)));
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        let end = cal::at_hour(Date::new(2026, 5, 7).unwrap(), 0);
        assert_eq!(
            times(&ui.model().dock.agenda.events[0]),
            Some((end - Span::minutes(150), end))
        );
    }

    fn week_with_task(hour: u32) -> Session<Sidebar> {
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 12).unwrap();
        model.dock.agenda.anchor = date;
        model.dock.agenda.test_now = Some(EpochMs::new(instant(cal::at_hour(date, hour))).unwrap());
        let task: Task = serde_json::from_value(serde_json::json!({
            "id":"task-1","title":"Write the brief","status":"todo","priority":"medium",
            "planning":{"estimate_minutes":45},"updated_at":0
        }))
        .unwrap();
        model.dock.board.items = Arc::new(vec![Arc::new(task)]);
        let mut ui = Session::new(model, 1280., 800.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-week", Input::Activate));
        ui
    }

    #[test]
    fn agenda_task_drop_stays_visible_when_the_list_appears() {
        use peel::ViewportPointer::*;
        let mut ui = week_with_task(22);
        let task = ui.node("calendar-task-0").unwrap().bounds;
        let first = SLOTS[4]
            .iter()
            .filter_map(|key| ui.node(key))
            .find(|n| n.bounds.height >= HOUR - 2.)
            .unwrap()
            .bounds;
        let (x, y) = (first.x + 8., first.y + 3.);
        assert!(ui.viewport_pointer(Press(task.x + 8., task.y + 8.)));
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        assert_eq!(
            ui.node("block-0-0")
                .expect("dropped block remains visible")
                .bounds
                .y,
            first.y
        );
    }

    #[test]
    fn agenda_rail_task_drag_creates_the_estimated_focus_block() {
        use peel::ViewportPointer::*;
        let date = Date::new(2026, 5, 12).unwrap();
        let mut ui = week_with_task(10);
        let task = ui.node("calendar-task-0").unwrap();
        assert_eq!(task.control.name(), "Write the brief");
        let row = task.bounds;
        let ten = ui.node("slot-4-10").expect("Thursday at ten").bounds;
        let x = ten.x + ten.width / 2.;
        let y = ten.y + 2.;
        let start_y = row.y + row.height / 2.;
        assert!(
            ui.viewport_pointer(Press(row.x + 24., start_y)),
            "rail task did not begin a drag"
        );
        let original = ui.backgrounds().to_vec();
        assert!(ui.viewport_pointer(Move(x, y)));
        let preview = ui.backgrounds().last().unwrap().bounds;
        assert_eq!(preview.height, 0.75 * HOUR);
        assert_eq!(preview.y, ten.y);
        assert!(preview.contains(x, y));
        assert!(ui.viewport_pointer(Move(row.x, row.y)));
        assert_eq!(ui.backgrounds(), original);
        assert!(ui.viewport_pointer(Release(row.x, row.y)));
        assert!(ui.model().dock.agenda.events.is_empty());
        assert!(ui.viewport_pointer(Press(row.x + 24., start_y)));
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Cancel));
        assert_eq!(ui.backgrounds(), original);
        assert!(!ui.viewport_pointer(Release(x, y)));
        assert!(ui.viewport_pointer(Press(row.x + 24., start_y)));
        assert!(ui.viewport_pointer(Move(x, y)));
        assert!(ui.viewport_pointer(Release(x, y)));
        let dock = &ui.model().dock;
        let [block] = dock.agenda.events.as_slice() else {
            panic!("expected exactly one focus block")
        };
        let start = cal::at_hour(date + Span::days(2), 10);
        assert_eq!(block.title, "Focus: Write the brief");
        assert_eq!(times(block), Some((start, start + Span::minutes(45))));
        assert!(dock.board.items[0].planning.has_time_block(&block.id));
        assert!(ui.node("calendar-task-0").is_none());
    }

    #[test]
    fn agenda_drag_down_wednesday_draws_the_same_range_as_gpui() {
        use peel::ViewportPointer::*;
        let mut ui = empty_day();
        ui.input("calendar-week", Input::Activate);
        let date = Date::new(2026, 5, 13).unwrap();
        let nine = ui.node("slot-3-9").unwrap().bounds;
        let eleven = ui.node("slot-3-11").unwrap().bounds;
        let x = nine.x + nine.width / 2.;
        let y = eleven.y + HOUR / 2.;
        let before = ui.backgrounds().to_vec();
        let version = ui.revision();
        for cancel in [true, false] {
            assert!(
                ui.viewport_pointer(Press(x, nine.y + 4.)),
                "no range gesture on Wednesday at 9"
            );
            assert!(ui.viewport_pointer(Move(x, y)));
            assert_eq!(ui.revision(), version);
            let preview = ui.backgrounds().last().unwrap().bounds;
            assert_eq!(preview.y, nine.y);
            assert_eq!(preview.height, 2.5 * HOUR);
            if cancel {
                assert!(ui.viewport_pointer(Cancel));
                assert!(!ui.viewport_pointer(Release(x, y)));
                assert_eq!(ui.backgrounds(), before);
                assert!(ui.model().dock.agenda.form.is_none());
            } else {
                assert!(ui.viewport_pointer(Release(x, y)));
            }
        }
        assert_eq!(ui.take_focus(), Some("agenda-title"));
        assert!(ui.input("calendar-composer-more", Input::Activate));
        let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
            panic!("expanded form")
        };
        let start = cal::at_hour(date, 9);
        let end = cal::at_hour(date, 11) + Span::minutes(30);
        assert_eq!(cal::parse_event_form_datetime(&f.start), Some(start));
        assert_eq!(cal::parse_event_form_datetime(&f.end), Some(end));
        ui.input("agenda-title", Input::Edit("Review".into()));
        ui.input("agenda-save", Input::Activate);
        assert_eq!(times(&ui.model().dock.agenda.events[0]), Some((start, end)));
    }

    #[test]
    fn agenda_time_grid_scroll_modal_midnight_and_cancel() {
        let mut ui = empty_day();
        let frame = ui.node("slot-0-19").unwrap().bounds;
        let (x, y) = (frame.x + 4., frame.y + 3.);
        assert!(ui.scroll_at(x, y, -10000.));
        assert!(ui.node("slot-0-0").is_some());
        assert!(ui.node("slot-0-23").is_none());
        ui.resize(1280., 650.);
        assert!(ui.scroll_at(x, y, 10000.));
        assert!(ui.input("slot-0-23", Input::Activate));
        assert!(!ui.scroll_at(x, y, -40.));
        assert!(ui.input("agenda-title", Input::Edit("Last call".into())));
        assert!(ui.input("calendar-composer-more", Input::Activate));
        let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
            panic!("expanded form")
        };
        assert_eq!(f.event.title, "Last call");
        let date = Date::new(2026, 5, 12).unwrap();
        assert_eq!(
            cal::parse_event_form_datetime(&f.start),
            Some(cal::at_hour(date, 23))
        );
        assert_eq!(
            cal::parse_event_form_datetime(&f.end),
            Some(cal::at_hour(date + Span::days(1), 0))
        );
        assert!(ui.input("agenda-cancel", Input::Activate));
        assert!(ui.model().dock.agenda.events.is_empty());
        assert!(ui.node("slot-0-23").is_some());
    }

    #[test]
    fn agenda_overlaps_are_separate_and_scroll_never_retargets_a_press() {
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 12).unwrap();
        let a = &mut model.dock.agenda;
        a.anchor = date;
        a.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 4))).unwrap());
        for (name, hour) in [("One", 4), ("Two", 4), ("Three", 22), ("All day", 0)] {
            let mut form = EventForm::at(cal::at_hour(date, hour));
            form.event.title = name.into();
            form.event.all_day = hour == 0;
            Arc::make_mut(&mut a.events).push(form.prepare().unwrap().0);
        }
        let mut ui = Session::new(model, 1280., 640.);
        ui.input("apps", Input::Activate);
        ui.input("apps-list", Input::Open(2));
        ui.input("calendar-day", Input::Activate);
        let schedule = ui.model().dock.agenda.blocks.clone();
        assert_eq!(schedule.events.len(), 3);
        assert_eq!(ui.model().dock.agenda.rows.items().len(), 4);
        let left = ui.node("block-0-0").unwrap();
        let before = left.control.button_binding().unwrap().clone();
        let r = left.bounds;
        let other = ui.node("block-0-1").unwrap().bounds;
        assert!(r.x + r.width <= other.x && r.y == other.y);
        assert!(ui.node("slot-0-4").is_none());
        assert!(ui.node("slot-0-5").is_some());
        assert!(ui.scroll_at(r.x + 2., r.y + 2., 10000.));
        assert!(Arc::ptr_eq(&schedule, &ui.model().dock.agenda.blocks));
        let last = ui.node("block-0-0").unwrap();
        assert_eq!(last.control.name(), "Three");
        assert!(last.control.button_binding().unwrap() != &before);
        assert!(ui.input("block-0-0", Input::Activate));
        let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
            panic!("open event")
        };
        assert_eq!(f.event.title, "Three");
    }

    #[test]
    fn agenda_first_event_keeps_chosen_hour_when_the_list_appears() {
        for last in [false, true] {
            let mut ui = empty_day();
            let mut hours = SLOTS[0].iter().filter_map(|&key| {
                let frame = ui.node(key)?.bounds;
                (frame.height >= HOUR - 2.).then_some((key, frame))
            });
            let (key, frame) = if last {
                hours.next_back()
            } else {
                hours.next()
            }
            .unwrap();
            assert!(ui.input(key, Input::Activate));
            assert!(ui.input("agenda-title", Input::Edit("Pairing 🍊".into())));
            assert!(ui.input("agenda-title", Input::Activate));
            assert!(ui.node("agenda-list").is_some());
            let block = ui
                .node("block-0-0")
                .expect("new event scrolled out of sight");
            assert!(block.bounds.height >= HOUR - 2.);
            if !last {
                assert_eq!(frame.y, block.bounds.y);
            }
        }
    }
}
