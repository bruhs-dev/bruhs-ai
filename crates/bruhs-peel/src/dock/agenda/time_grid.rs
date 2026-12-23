use super::*;
use bruhs_models::calendar::{assign_lanes, HOUR_PX_DEFAULT};
use bruhs_ui::clock_format;
use peel::{input, vertical_viewport, Rgb, TextStyle};

mod month;
mod overview;

impl Sidebar {
    pub(crate) fn calendar_keys_live(&self) -> bool {
        self.dock.page == Page::Calendar && !self.dock.agenda.links.visiting()
    }

    pub(crate) fn calendar_key(command: &str) -> Option<Action> {
        Some(edit(match command {
            "calendar.today" => Edit::Today,
            "calendar.next" => Edit::Shift(1),
            "calendar.previous" => Edit::Shift(-1),
            "calendar.view.day" => Edit::Mode(Mode::Day),
            "calendar.view.week" => Edit::Mode(Mode::Week),
            "calendar.view.month" => Edit::Mode(Mode::Month),
            "calendar.newEvent" => Edit::New,
            _ => return None,
        }))
    }
}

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
    month: month::Month,
    headers: Vec<Vec<overview::Entry>>,
    overflow: Vec<(Key, Date, Rows)>,
    gaps: Vec<[(f64, f64); 24]>,
}

impl Schedule {
    pub(super) fn segment_hour(&self, binding: &peel::ButtonBinding) -> Option<u32> {
        let segment = self.events.iter().find(|block| &block.binding == binding)?;
        Some(if segment.top == 0. {
            0
        } else {
            segment.start.hour()
        })
    }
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
    color: Option<String>,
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
    pub(super) fn range(&self) -> (Date, i64) {
        match self.mode {
            Mode::Month => (cal::month_grid_start(self.anchor), 42),
            Mode::Week => (cal::week_start(self.anchor), 7),
            Mode::Day => (self.anchor, 1),
        }
    }
    pub(super) fn rebuild_blocks(&mut self, meetings: bool, tasks: &[Arc<Task>]) {
        self.blocks = Arc::default();
        if cfg!(target_os = "macos") && !meetings && self.mode == Mode::Month {
            self.blocks = Arc::new(Schedule {
                month: self.month_entries(tasks),
                ..Default::default()
            });
            return;
        }
        if meetings || self.mode == Mode::Month {
            return;
        }
        if cfg!(target_os = "macos") && !(self.mode == Mode::Day && self.narrow) {
            self.set_grid_cells();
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
                        event.color.clone(),
                    ));
                }
            }
        }
        let mut schedule = Schedule::default();
        if cfg!(target_os = "macos") {
            schedule.headers = self.all_day_headers(first, len, tasks);
        }
        for (day, records) in days.into_iter().enumerate() {
            let spans: Vec<_> = records.iter().map(|r| (r.3, r.4)).collect();
            let layout = assign_lanes(&spans);
            let first = schedule.events.len();
            for position in layout.placements {
                let (item, start, end, from, to, movable, ref color) = records[position.index];
                schedule.events.push(Block {
                    day,
                    lane: position.lane,
                    lanes: layout.lanes,
                    top: points(from),
                    height: points(to - from).max(HOUR / 2.),
                    movable,
                    color: color.clone(),
                    title: item.label.clone(),
                    start,
                    end,
                    id: item.id,
                    binding: Default::default(),
                });
            }
            schedule.gaps.push(free_hours(&schedule.events[first..]));
        }
        if let Some((id, binding)) = self.day_opener() {
            if let Some(block) = schedule.events.iter_mut().find(|entry| entry.id == id) {
                block.binding = binding;
            } else if let Some(entry) = schedule
                .headers
                .iter_mut()
                .flatten()
                .find(|entry| entry.id == id)
            {
                entry.binding = binding;
            }
        }
        self.cache_overflow(&mut schedule, first);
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
        let week = if cfg!(target_os = "macos") && !self.rows.items().is_empty() {
            self.grid_opener()
        } else {
            column([label(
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
            .background(theme.window)
        };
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
        let all_day = self.all_day_row(&days, edge);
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
        let mut body = vec![row(header).height(31).gap(1).background(edge)];
        body.extend(all_day);
        body.push(viewport.background(theme.window));
        column(body).gap(1).background(rule)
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
            let top = if cfg!(target_os = "macos") {
                (y + 5.).max(visible.y)
            } else {
                y + 5.
            };
            let fits = !cfg!(target_os = "macos") || top + 18. <= bottom.min(y + HOUR);
            if fits && (today.is_none() || now + 9. <= top - 3. || now - 9. >= top + 10.) {
                items.push((
                    frame(4., top, axis - 6., 18.),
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
            let slot = if cfg!(target_os = "macos") {
                b.button(key, (b.top + b.height).min(bottom) - b.top.max(visible.y))
            } else {
                button(
                    key,
                    &*b.title,
                    edit(Edit::Block(b.id, key, b.binding.clone())),
                )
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
                .corner_radius(7)
            };
            let slot = if b.movable {
                slot.drag_to_viewport(EVENT_GROUP, index as u64)
            } else {
                slot
            };
            let slot = if cfg!(target_os = "macos") {
                b.accent(slot)
            } else {
                slot
            };
            items.push((frame(x + 2., b.top, lane - 4., b.height - 1.), slot));
        }
        items
    }
}

#[cfg(test)]
mod tests;
