use super::*;
use bruhs_models::{
    CalendarEvent, CalendarMode as Mode, EpochMs, MeetingNote, MeetingNoteDraft, Uuid,
};
use bruhs_ui::calendar::{
    self as cal, local_offset_minutes_east as offset, Date, DateTime,
    PersistedCalendarEvent as Appointment, Span,
};
use std::{collections::HashSet, sync::Arc};
mod booking;
mod day_plan;
mod folders;
mod history;
pub(crate) use day_plan::DayPlanReceipt;
mod scheduling;
mod style;
mod time_grid;
mod upcoming;
mod view;

const STORED: &str = "%Y-%m-%dT%H:%M:%S";

#[derive(Clone)]
pub(crate) enum Edit {
    DayPlan(day_plan::Command),
    Booking(booking::Command),
    Calendar,
    Meetings,
    Folder(folders::Command),
    History(history::Command),
    Upcoming { id: Arc<str>, read_only: bool },
    Mode(Mode),
    Shift(i32),
    Today,
    Rail,
    Drawer(bool),
    Unscheduled(u64),
    FindTime(usize),
    DropTask(usize, DateTime, f64),
    Retime(u64, DateTime, DateTime, f64),
    Planning(bool),
    AdjustHours(bool, i16),
    ProtectFocus,
    ChooseTask,
    AskAgent,
    Schedule,
    MoreTasks,
    Browse(i32),
    Pick(Date),
    Date(Date),
    ScrollTime(f64),
    Slot(DateTime, DateTime, f64),
    MoreOptions,
    Search(String),
    Open(u64),
    New,
    Title(String),
    Body(String),
    Start(String),
    End(String),
    AllDay,
    Color(&'static str),
    Save,
    Delete,
    Confirm,
    Cancel,
}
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

fn edit(e: Edit) -> Action {
    action(Event::Agenda(e))
}

#[derive(Clone, Copy)]
enum Target {
    Event(usize),
    Provider(usize),
    Task(u64),
    Note(usize),
}

pub(crate) struct Agenda {
    pub events: Arc<Vec<Appointment>>,
    pub notes: Arc<Vec<MeetingNote>>,
    pub(crate) meeting_folders: Arc<Vec<bruhs_models::MeetingFolder>>,
    folders: folders::Folders,
    history: history::History,
    pub(crate) google_events: Arc<Vec<CalendarEvent>>,
    provider: Vec<Appointment>,
    upcoming: Option<upcoming::Upcoming>,
    mode: Mode,
    narrow: bool,
    anchor: Date,
    time_offset: Option<f64>,
    reveal_hour: Option<u32>,
    grid_binding: peel::ButtonBinding,
    blocks: Arc<time_grid::Schedule>,
    browsing: Option<Date>,
    pub(crate) rail_hidden: bool,
    pub(crate) drawer: bool,
    pub(crate) preferences: Arc<bruhs_models::SchedulingPreferences>,
    pub(crate) day_plan_undo: Option<Arc<DayPlanReceipt>>,
    day_plan: day_plan::Review,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) test_now: Option<EpochMs>,
    rail: scheduling::Rail,
    links: booking::Links,
    query: String,
    rows: Rows,
    targets: Vec<Target>,
    counts: [usize; 42],
    first_key: u64,
    form: Option<Form>,
    editor_id: u64,
    confirm: bool,
    error: Option<&'static str>,
}

impl Default for Agenda {
    fn default() -> Self {
        Self {
            events: Arc::default(),
            notes: Arc::default(),
            meeting_folders: Arc::default(),
            folders: Default::default(),
            history: Default::default(),
            google_events: Arc::default(),
            provider: vec![],
            upcoming: None,
            mode: Mode::Month,
            narrow: false,
            anchor: cal::now().date(),
            time_offset: None,
            reveal_hour: None,
            grid_binding: Default::default(),
            blocks: Arc::default(),
            browsing: None,
            rail_hidden: false,
            drawer: false,
            preferences: Default::default(),
            day_plan_undo: None,
            day_plan: Default::default(),
            #[cfg(any(test, feature = "test-support"))]
            test_now: std::env::var("BRUHS_VISUAL_PLAN_MS").ok().map(|value| {
                let ms = value.parse().expect("planning clock");
                assert_eq!(
                    wall(ms).expect("planning instant").date(),
                    cal::now().date(),
                    "capture crossed midnight"
                );
                EpochMs::new(ms).expect("planning instant")
            }),
            rail: Default::default(),
            links: Default::default(),
            query: String::new(),
            rows: Rows::default(),
            targets: vec![],
            counts: [0; 42],
            first_key: 0,
            form: None,
            editor_id: 0,
            confirm: false,
            error: None,
        }
    }
}

fn wall(ms: i64) -> Option<DateTime> {
    cal::wall_clock_from_instant(ms, offset)
}
fn instant(dt: DateTime) -> i64 {
    cal::instant_from_wall_clock(dt, offset)
}

fn instants(a: &Appointment) -> Option<(i64, i64)> {
    let (s, e) = match a.start_at_ms.zip(a.end_at_ms) {
        Some(pair) => pair,
        None => (
            instant(DateTime::parse(&a.start_at, STORED).ok()?),
            instant(DateTime::parse(&a.end_at, STORED).ok()?),
        ),
    };
    (e > s).then_some((s, e))
}
fn times(a: &Appointment) -> Option<(DateTime, DateTime)> {
    let (s, e) = instants(a)?;
    Some((wall(s)?, wall(e)?))
}

struct EventForm {
    quick: Option<Rect>,
    event: Appointment,
    start: String,
    end: String,
    existing: bool,
    original_all_day: bool,
    read_only: bool,
}

impl EventForm {
    fn new(anchor: Date) -> Self {
        let current = cal::now();
        let start = if anchor == current.date() {
            cal::default_event_start(current)
        } else {
            cal::at_hour(anchor, 9)
        };
        Self::at(start)
    }
    fn at(start: DateTime) -> Self {
        Self {
            quick: None,
            event: Appointment {
                id: Uuid::new_v4().to_string(),
                color: Some("persimmon".into()),
                ..Default::default()
            },
            start: cal::format_event_form_datetime(start),
            end: cal::format_event_form_datetime(start + Span::hours(1)),
            existing: false,
            original_all_day: false,
            read_only: false,
        }
    }
    fn from(event: &Appointment, read_only: bool) -> Option<Self> {
        let (start, end) = times(event)?;
        Some(Self {
            quick: None,
            event: event.clone(),
            start: cal::format_event_form_datetime(start),
            end: cal::format_event_form_datetime(end),
            existing: true,
            original_all_day: event.all_day,
            read_only,
        })
    }
    fn prepare(&self) -> Result<(Appointment, Date), &'static str> {
        if self.read_only {
            return Err("This event is read only.");
        }
        let mut a = self.event.clone();
        a.title = a.title.trim().to_string();
        if a.title.is_empty() {
            return Err("Enter an event title.");
        }
        let parse = |s: &str| {
            cal::parse_event_form_datetime(s)
                .filter(|d| (1..=9998).contains(&d.date().year()))
                .ok_or("Use a valid date and time in YYYY-MM-DDTHH:MM format.")
        };
        let start = parse(&self.start)?;
        let end = if a.all_day { start } else { parse(&self.end)? };
        let (start, end) = cal::normalize_event_form_times(start, end, a.all_day);
        let original = times(&a).filter(|(s, e)| {
            cal::format_event_form_datetime(*s) == self.start
                && cal::format_event_form_datetime(*e) == self.end
                && self.original_all_day == a.all_day
        });
        let (start, end) = original.unwrap_or((start, end));
        if original.is_none() || a.start_at_ms.zip(a.end_at_ms).is_none() {
            a.start_at_ms = Some(instant(start));
            a.end_at_ms = Some(instant(end));
        }
        let (start, end) = times(&a).ok_or("Choose an end after the start.")?;
        a.start_at = start.format(STORED).to_string();
        a.end_at = end.format(STORED).to_string();
        Ok((a, start.date()))
    }
}

enum Form {
    Event(EventForm),
    Note(MeetingNoteDraft),
}

impl Agenda {
    pub fn editing(&self) -> bool {
        self.form.is_some() || self.drawer || self.folder_open() || self.history.summary.is_some()
    }
    pub(crate) fn leave_history(&mut self, cx: &mut Context<Action>) {
        self.history.clear(cx)
    }
    pub fn load_provider(&mut self, events: Vec<CalendarEvent>) {
        self.google_events = Arc::new(events);
        self.project_provider(&[], &[]);
    }

    pub(super) fn project_provider(
        &mut self,
        calendars: &[bruhs_models::Calendar],
        accounts: &[bruhs_models::GoogleCalendarSyncState],
    ) {
        self.upcoming = None;
        self.provider.clear();
        let mut ids: HashSet<_> = self.events.iter().map(|a| a.id.as_str()).collect();
        let mut invitations = HashSet::new();
        for raw in
            bruhs_models::calendar::sync::visible_events(&self.google_events, calendars, accounts)
        {
            let normalized;
            let e = if raw.all_day {
                let mut local = raw.clone();
                local.normalize_provider_all_day(offset);
                normalized = local;
                &normalized
            } else {
                raw
            };
            let mut a = Appointment {
                all_day: e.all_day,
                start_at_ms: Some(EpochMs::saturating_from_f64(e.start_at_ms).as_millis()),
                end_at_ms: Some(EpochMs::saturating_from_f64(e.end_at_ms).as_millis()),
                ..Default::default()
            };
            if times(&a).is_none()
                || !ids.insert(raw.id.as_str())
                || raw
                    .google_event_id
                    .as_ref()
                    .is_some_and(|id| !invitations.insert(id))
            {
                continue;
            }
            let mut notes = e.notes.clone().unwrap_or_default();
            if let Some(location) = &e.location {
                if !notes.is_empty() {
                    notes.push('\n');
                }
                notes.push_str(location);
            }
            a.id = e.id.clone();
            a.title = e.title.clone();
            a.notes = Some(notes);
            a.color = e.color.clone();
            self.provider.push(a);
        }
    }
    fn range(&self) -> (Date, i64) {
        match self.mode {
            Mode::Month => (cal::month_grid_start(self.anchor), 42),
            Mode::Week => (cal::week_start(self.anchor), 7),
            Mode::Day => (self.anchor, 1),
        }
    }
    pub(super) fn refresh(&mut self, meetings: bool, items: &[Arc<Task>]) {
        self.grid_binding = Default::default();
        if meetings || self.mode == Mode::Month {
            self.time_offset = None;
            self.reveal_hour = None;
        }
        self.first_key += self.targets.len() as u64;
        self.targets.clear();
        self.counts.fill(0);
        let mut rows = Vec::new();
        if meetings {
            let query = self.query.trim().to_lowercase();
            for (i, n) in self.notes.iter().enumerate() {
                if !self.folders.includes(&n.id) {
                    continue;
                }
                if query.is_empty()
                    || n.title.to_lowercase().contains(&query)
                    || n.body.to_lowercase().contains(&query)
                {
                    self.targets.push(Target::Note(i));
                    rows.push(
                        Item::new(0, n.title.as_str()).detail(n.body.lines().next().unwrap_or("")),
                    );
                }
            }
        } else {
            self.upcoming = None;
            self.rail = scheduling::Rail::new(items);
            let (first, len) = self.range();
            let mut dates = vec![];
            for (target, a) in self
                .events
                .iter()
                .enumerate()
                .map(|(i, a)| (Target::Event(i), a))
                .chain(
                    self.provider
                        .iter()
                        .enumerate()
                        .map(|(i, a)| (Target::Provider(i), a)),
                )
            {
                let Some((s, e)) = times(a) else { continue };
                let left = s.date().unix_days() - first.unix_days();
                let right = e.date().unix_days() - first.unix_days()
                    + i64::from(e != cal::at_hour(e.date(), 0));
                let span = left.max(0)..right.min(len);
                if span.is_empty() {
                    continue;
                }
                for i in span {
                    self.counts[usize::try_from(i).expect("visible day")] += 1;
                }
                let time = if a.all_day {
                    "All day".to_string()
                } else {
                    format!(
                        "{} – {}",
                        s.format(bruhs_ui::clock_format::pattern()),
                        e.format(bruhs_ui::clock_format::pattern())
                    )
                };
                let mut item =
                    Item::new(0, a.title.as_str()).detail(format!("{}, {time}", s.date()));
                if matches!(target, Target::Provider(_)) {
                    item = item.trailing("Read only");
                }
                dates.push(((s.date(), !a.all_day, s), target, item));
            }
            for (id, task) in (0..).zip(items) {
                let Some(date) = task
                    .due_date
                    .as_ref()
                    .and_then(|s| Date::parse(s, "%Y-%m-%d").ok())
                else {
                    continue;
                };
                let i = date.unix_days() - first.unix_days();
                if (0..len).contains(&i) {
                    self.counts[usize::try_from(i).expect("visible day")] += 1;
                    dates.push((
                        (date, false, cal::at_hour(date, 0)),
                        Target::Task(id),
                        Item::new(0, task.title.as_str())
                            .detail(format!("Due {date}"))
                            .trailing("Task"),
                    ));
                }
            }
            if self.narrow && self.mode == Mode::Day {
                dates.sort_by_key(|((_, timed, start), target, _)| {
                    let event = match *target {
                        Target::Event(i) => &self.events[i],
                        Target::Provider(i) => &self.provider[i],
                        Target::Task(_) | Target::Note(_) => return (true, None),
                    };
                    (false, Some((*timed, *start, &event.title, &event.id)))
                });
            } else {
                dates.sort_by_key(|r| r.0);
            }
            for (_, target, item) in dates {
                self.targets.push(target);
                rows.push(item);
            }
        }
        for (id, row) in (self.first_key..).zip(&mut rows) {
            row.id = id;
        }
        self.rows = Rows::new(rows).expect("unique agenda keys");
        self.rebuild_blocks(meetings);
    }

    fn begin(&mut self, form: Form, cx: &mut Context<Action>) {
        self.editor_id += 1;
        self.confirm = false;
        self.error = None;
        cx.focus(if matches!(&form,Form::Event(e) if e.read_only) {
            "agenda-cancel"
        } else {
            "agenda-title"
        });
        if let Form::Note(draft) = &form {
            self.begin_filing(draft);
        }
        self.form = Some(form);
    }

    fn retime(
        &mut self,
        key: u64,
        start: DateTime,
        end: DateTime,
        offset: f64,
        copy: Option<&mut crate::workspace_copy::CopyWriter>,
        cx: &mut Context<Action>,
    ) -> Option<()> {
        let row = usize::try_from(key.checked_sub(self.first_key)?).ok()?;
        let &Target::Event(index) = self.targets.get(row)? else {
            return None;
        };
        let event = self.events.get(index)?;
        if event.all_day
            || event.id.is_empty()
            || self.events.iter().filter(|e| e.id == event.id).count() != 1
            || start >= end
        {
            return None;
        }
        let (old_start, old_end) = times(event)?;
        let (old_s, old_e) = instants(event)?;
        let s = if old_start == start {
            old_s
        } else {
            instant(start)
        };
        let e = if old_end == end { old_e } else { instant(end) };
        if e <= s || wall(s)? != start || wall(e)? != end {
            return None;
        }
        let event = &mut Arc::make_mut(&mut self.events)[index];
        event.start_at_ms = Some(s);
        event.end_at_ms = Some(e);
        event.start_at = start.format(STORED).to_string();
        event.end_at = end.format(STORED).to_string();
        if let Some(writer) = copy {
            writer.save_agenda("calendar_events", &event.id, Some(&*event), cx);
        }
        self.time_offset = Some(offset);
        self.reveal_hour = None;
        Some(())
    }

    fn commit(
        &mut self,
        delete: bool,
        mut copy: Option<&mut crate::workspace_copy::CopyWriter>,
        cx: &mut Context<Action>,
    ) -> Result<(), &'static str> {
        match self.form.as_ref().ok_or("No active edit.")? {
            Form::Note(draft) => {
                let notes = Arc::make_mut(&mut self.notes);
                let saved = if delete {
                    let current = MeetingNote::find_unique(notes, &draft.id)
                        .map_err(|_| "Note no longer unique.")?;
                    draft
                        .check_current(Some(current))
                        .map_err(|e| e.message())?;
                    notes.retain(|n| n.id != draft.id);
                    None
                } else {
                    Some(
                        draft
                            .apply(notes, EpochMs::now().as_millis())
                            .map_err(|e| e.message())?,
                    )
                };
                let id = draft.id.clone();
                let filed = self.save_filing(&id, delete);
                if let Some(writer) = copy.take() {
                    writer.save_agenda("meeting_notes", &id, saved.as_ref(), cx);
                    if filed {
                        writer.save_meeting_folders(self.meeting_folders.clone(), cx);
                    }
                }
                self.query.clear();
            }
            Form::Event(f) => {
                self.upcoming = None;
                let id = &f.event.id;
                if f.read_only
                    || id.is_empty()
                    || self.events.iter().filter(|e| &e.id == id).count() != usize::from(f.existing)
                {
                    return Err("Event identity is missing or ambiguous.");
                }
                let saved = if delete {
                    Arc::make_mut(&mut self.events).retain(|a| &a.id != id);
                    None
                } else {
                    let (a, date) = f.prepare()?;
                    self.anchor = date;
                    if f.quick.is_some() {
                        self.reveal_hour = times(&a).map(|(start, _)| start.hour());
                    }
                    let events = Arc::make_mut(&mut self.events);
                    if let Some(old) = events.iter_mut().find(|e| &e.id == id) {
                        *old = a.clone();
                    } else {
                        events.insert(0, a.clone());
                    }
                    Some(a)
                };
                if let Some(writer) = copy.take() {
                    writer.save_agenda("calendar_events", id, saved.as_ref(), cx);
                }
            }
        }
        Ok(())
    }
}

impl Sidebar {
    pub(super) fn open_meeting_record(
        &mut self,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if self.dock.open() {
            return Err("Finish the current edit before opening a meeting note.".into());
        }
        let note = MeetingNote::find_unique(&self.dock.agenda.notes, id)
            .map_err(|error| error.to_string())?;
        let draft = MeetingNoteDraft::edit(note);
        self.dock.agenda.query.clear();
        self.enter_agenda(true, cx);
        self.dock.agenda.begin(Form::Note(draft), cx);
        Ok(())
    }

    fn enter_agenda(&mut self, meetings: bool, cx: &mut Context<Action>) {
        self.details = None;
        self.dock.agenda.drawer = false;
        self.dock.agenda.links.leave();
        self.compact_detail = true;
        self.dock.agenda.leave_history(cx);
        self.dock.page = if meetings {
            Page::Meetings
        } else {
            Page::Calendar
        };
        self.dock.agenda.refresh(meetings, &self.dock.board.items);
        if !meetings {
            self.dock.inbox.refresh(false, cx);
        }
        cx.focus("agenda-new");
    }

    pub(crate) fn show_agenda(&mut self, meetings: bool, new_note: bool, cx: &mut Context<Action>) {
        self.enter_agenda(meetings, cx);
        if new_note {
            cx.emit(edit(Edit::New));
        } else if meetings && self.dock.library.available() {
            self.edit_history(history::Command::Show(history::Section::All), cx);
        }
    }

    pub(super) fn edit_agenda(&mut self, cmd: Edit, cx: &mut Context<Action>) {
        if !self.dock.page.agenda() {
            return;
        }
        let meetings = self.dock.page == Page::Meetings;
        let a = &mut self.dock.agenda;
        if let Edit::History(command) = cmd {
            if meetings {
                self.edit_history(command, cx);
            }
            return;
        }
        if a.history.summary.is_some() {
            return;
        }
        if a.history.section.is_some() && matches!(cmd, Edit::Search(_) | Edit::Open(_)) {
            return;
        }
        if let Edit::Folder(command) = cmd {
            if meetings {
                self.edit_folder(command, cx);
            }
            return;
        }
        if a.folder_open() {
            return;
        }
        if let Edit::Booking(command) = cmd {
            if !meetings && a.form.is_none() {
                self.booking(command, cx);
            }
            return;
        }
        if a.links.visiting() {
            return;
        }
        if let Some(form) = &mut a.form {
            a.error = None;
            match cmd {
                Edit::MoreOptions => {
                    if let Form::Event(f) = form {
                        f.quick = None;
                        cx.focus("agenda-title");
                    }
                    return;
                }
                Edit::Cancel if a.confirm => {
                    a.confirm = false;
                    cx.focus("agenda-title");
                    return;
                }
                Edit::Cancel => {
                    a.form = None;
                    cx.focus("agenda-new");
                    return;
                }
                Edit::Delete => {
                    a.confirm = true;
                    cx.focus("agenda-cancel");
                    return;
                }
                Edit::Save | Edit::Confirm => {
                    if matches!(form, Form::Event(f) if f.quick.is_some() && f.event.title.trim().is_empty())
                    {
                        return;
                    }
                    let delete = matches!(cmd, Edit::Confirm);
                    if delete != a.confirm {
                        return;
                    }
                    if let Err(message) = a.commit(delete, self.workspace_copy.as_mut(), cx) {
                        a.error = Some(message);
                        return;
                    }
                    a.form = None;
                    a.refresh(meetings, &self.dock.board.items);
                    self.schedule_checkpoint(cx, false);
                    cx.focus("agenda-new");
                }
                _ => match (form, cmd) {
                    (Form::Note(f), Edit::Title(v)) => f.title = v,
                    (Form::Note(f), Edit::Body(v)) => f.body = v,
                    (Form::Event(f), Edit::Title(v)) => f.event.title = v,
                    (Form::Event(f), Edit::Body(v)) => f.event.notes = (!v.is_empty()).then_some(v),
                    (Form::Event(f), Edit::Start(v)) => f.start = v,
                    (Form::Event(f), Edit::End(v)) => f.end = v,
                    (Form::Event(f), Edit::Color(token)) => f.event.color = Some(token.into()),
                    (Form::Event(f), Edit::AllDay) => f.event.all_day = !f.event.all_day,
                    _ => {}
                },
            }
            return;
        }
        match cmd {
            Edit::Retime(key, start, end, offset)
                if !meetings && !a.drawer && a.mode != Mode::Month =>
            {
                if a.retime(key, start, end, offset, self.workspace_copy.as_mut(), cx)
                    .is_some()
                {
                    a.refresh(false, &self.dock.board.items);
                    self.schedule_checkpoint(cx, false);
                }
                return;
            }
            Edit::ScrollTime(y) if !meetings && !a.drawer && a.mode != Mode::Month => {
                a.time_offset = Some(y);
                a.reveal_hour = None;
                return;
            }
            Edit::Slot(start, end, offset) if !meetings && !a.drawer && a.mode != Mode::Month => {
                let (first, count) = a.range();
                if !(0..count).contains(&(start.date().unix_days() - first.unix_days())) {
                    return;
                }
                a.time_offset = Some(offset);
                a.reveal_hour = None;
                let mut draft = EventForm::at(start);
                draft.end = cal::format_event_form_datetime(end);
                draft.quick = cx.button_anchor();
                return a.begin(Form::Event(draft), cx);
            }
            Edit::DayPlan(command) if !meetings && !a.drawer => {
                return self.change_day_plan(command, cx);
            }
            Edit::Calendar | Edit::Meetings => {
                let meetings = matches!(cmd, Edit::Meetings);
                self.show_agenda(meetings, false, cx);
                cx.focus(if meetings {
                    "agenda-meetings"
                } else {
                    "agenda-calendar"
                });
                return;
            }
            Edit::New => {
                a.history.clear(cx);
                let form = if meetings {
                    Form::Note(MeetingNoteDraft::new(None))
                } else {
                    Form::Event(EventForm::new(a.anchor))
                };
                return a.begin(form, cx);
            }
            Edit::Upcoming { id, read_only } if meetings => {
                let source = if read_only {
                    a.provider.as_slice()
                } else {
                    a.events.as_slice()
                };
                let mut matches = source.iter().filter(|event| event.id == id.as_ref());
                let Some(event) = matches.next() else { return };
                if matches.next().is_some() {
                    return;
                }
                let Some(form) = EventForm::from(event, read_only) else {
                    return;
                };
                a.anchor = times(event).expect("validated event").0.date();
                a.begin(Form::Event(form), cx);
                return;
            }
            Edit::Open(key) => {
                let Some(i) = key
                    .checked_sub(a.first_key)
                    .and_then(|i| usize::try_from(i).ok())
                else {
                    return;
                };
                let Some(&target) = a.targets.get(i) else {
                    return;
                };
                let form = match target {
                    Target::Note(i) => Some(Form::Note(MeetingNoteDraft::edit(&a.notes[i]))),
                    Target::Event(i) => EventForm::from(&a.events[i], false).map(Form::Event),
                    Target::Provider(i) => EventForm::from(&a.provider[i], true).map(Form::Event),
                    Target::Task(id) => {
                        self.show_tasks(cx);
                        self.dock.board.reveal(id, cx);
                        return;
                    }
                };
                if let Some(form) = form {
                    a.begin(form, cx);
                }
                return;
            }
            Edit::Browse(delta) => {
                let month = cal::shift_month(a.browsing.unwrap_or(a.anchor), delta);
                if (1..=9998).contains(&month.year()) {
                    a.browsing = Some(month);
                }
                return;
            }
            Edit::Pick(date) => {
                a.anchor = date;
                a.browsing = None;
            }
            Edit::Drawer(show) if !meetings => {
                a.drawer = show;
                cx.focus(if show {
                    "calendar-drawer-close"
                } else {
                    "calendar-rail"
                });
                return;
            }
            Edit::Rail => {
                a.drawer = false;
                a.rail_hidden = !a.rail_hidden;
                if let Some(copy) = &mut self.workspace_copy {
                    copy.save_calendar_rail(a.rail_hidden, cx);
                }
                self.schedule_checkpoint(cx, false);
                return;
            }
            Edit::FindTime(_)
            | Edit::DropTask(..)
            | Edit::Planning(_)
            | Edit::AdjustHours(..)
            | Edit::ProtectFocus
            | Edit::ChooseTask
            | Edit::AskAgent
            | Edit::Schedule
                if !meetings && (a.drawer || !a.rail_hidden) =>
            {
                self.plan(cmd, cx);
                return;
            }
            Edit::MoreTasks if !meetings => {
                self.show_tasks(cx);
                return;
            }
            Edit::Unscheduled(id) if !meetings => {
                if a.rail.contains(id) {
                    self.show_tasks(cx);
                    self.dock.board.reveal(id, cx);
                }
                return;
            }
            Edit::Mode(mode) => a.mode = mode,
            Edit::Date(date) => {
                a.anchor = date;
                a.mode = Mode::Day;
            }
            Edit::Search(s) => a.query = s,
            Edit::Today => {
                a.anchor = cal::now().date();
                a.browsing = None;
            }
            Edit::Shift(n) => {
                let date = match a.mode {
                    Mode::Month => cal::shift_month(a.anchor, n),
                    Mode::Day | Mode::Week => a
                        .anchor
                        .add_days(i64::from(n) * if a.mode == Mode::Day { 1 } else { 7 })
                        .unwrap_or(a.anchor),
                };
                if (1..=9998).contains(&date.year()) {
                    a.anchor = date;
                }
            }
            _ => return,
        }
        a.refresh(meetings, &self.dock.board.items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite(owner: &str) -> CalendarEvent {
        serde_json::from_value(serde_json::json!({
            "id": owner, "calendar_id":owner, "google_event_id":"shared", "title":owner,
            "start_at_ms":1000000,"end_at_ms":2000000,"all_day":false,"created_at":0,"updated_at":0
        }))
        .unwrap()
    }

    fn calendar_for(
        owner: &str,
    ) -> (
        bruhs_models::GoogleCalendarSyncState,
        bruhs_models::Calendar,
    ) {
        let mut calendar = bruhs_models::Calendar::new_google(owner, owner, true);
        calendar.id = owner.into();
        calendar.account = Some(owner.into());
        (
            bruhs_models::GoogleCalendarSyncState::connected(Some(format!("{owner}@example.test")))
                .with_account(owner),
            calendar,
        )
    }

    #[test]
    fn agenda_inbox_pause_exposes_the_other_copy_of_a_shared_invitation() {
        use crate::chat::{InboxData, InboxRequest, InboxService};
        use peel::{Input, Session};
        let mut model = Sidebar::fixture();
        model
            .dock
            .agenda
            .load_provider(vec![invite("a"), invite("b")]);
        model.dock.inbox.service = Some(InboxService::new(|request| async move {
            let (mut a, first) = calendar_for("a");
            let (b, second) = calendar_for("b");
            match request {
                InboxRequest::List | InboxRequest::ListCalendars => {}
                InboxRequest::Pause { account, paused } => {
                    assert_eq!(account, "a");
                    a.paused = paused;
                }
                _ => panic!("unexpected account action"),
            }
            InboxData {
                google: Some((vec![a, b], vec![first, second])),
                ..Default::default()
            }
        }));
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-connect", Input::Activate));
        ui.poll_local(|| {});
        for expected in ["a", "b", "a"] {
            let items = &ui.model().dock.agenda.provider;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].title, expected);
            let peel::Control::List { rows, .. } = &ui.node("inbox-overview").unwrap().control
            else {
                panic!("missing account controls")
            };
            let calendar = rows
                .items()
                .iter()
                .find(|row| &*row.label == "Calendar")
                .unwrap();
            assert!(ui.input("inbox-overview", Input::Open(calendar.id)));
            ui.poll_local(|| {});
        }
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("calendar-accounts"));
    }

    #[test]
    fn agenda_connect_opens_inbox_and_returns_to_the_invoking_control_offline() {
        use peel::{Input, Session};
        let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(
            ui.input("calendar-connect", Input::Activate),
            "missing Calendar connection link"
        );
        assert_eq!(ui.node("dock-title").unwrap().control.name(), "Inbox");
        assert!(ui.node("inbox-unavailable").is_some());
        assert!(!ui.input("inbox-add", Input::Activate));
        assert!(!ui.character('c', None));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("calendar-connect"));
        assert!(ui.model().dock.page == Page::Calendar);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-inbox", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("settings"));
    }

    #[test]
    fn meetings_opens_the_next_three_timed_events_with_their_original_permissions() {
        use peel::{Input, Session};
        let mut model = Sidebar::fixture();
        let a = &mut model.dock.agenda;
        let day = Date::new(2026, 5, 12).unwrap();
        let at = |hour| instant(cal::at_hour(day, 0) + Span::hours(hour));
        a.test_now = EpochMs::new(at(10)).ok();
        let event = |title: &str, hour, all_day| Appointment {
            id: title.into(),
            title: title.into(),
            start_at_ms: Some(at(hour)),
            end_at_ms: Some(at(hour + 1)),
            all_day,
            ..Default::default()
        };
        a.events = Arc::new(vec![
            event("Already over", 9, false),
            event("Holiday", 10, true),
            event("Too late", 48, false),
            event("Tomorrow", 35, false),
            event("Current", 10, false),
        ]);
        a.provider = vec![event("Synced", 13, false)];
        let mut ui = Session::new(model, 1280., 800.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("agenda-meetings", Input::Activate));
        let title = |ui: &Session<Sidebar>, key| {
            ui.node(key)
                .expect("missing upcoming meeting")
                .control
                .name()
                .to_string()
        };
        assert_eq!(title(&ui, "meeting-next-0"), "Current");
        assert_eq!(title(&ui, "meeting-time-0"), "Now");
        assert_eq!(title(&ui, "meeting-next-1"), "Synced");
        assert_eq!(title(&ui, "meeting-next-2"), "Tomorrow");
        assert!(title(&ui, "meeting-time-2").starts_with("Wed "));
        assert!(ui.input("agenda-search", Input::Edit("unmatched".into())));
        assert!(ui.input("meeting-next-1", Input::Activate));
        assert_eq!(ui.take_focus(), Some("agenda-cancel"));
        assert!(ui.node("agenda-details").is_some());
        assert!(ui.node("agenda-save").is_none());
        assert!(ui.input("agenda-cancel", Input::Activate));
        assert!(ui.input("meeting-next-2", Input::Activate));
        assert_eq!(ui.take_focus(), Some("agenda-title"));
        assert!(ui.input("agenda-title", Input::Edit("Rescheduled".into())));
        assert!(ui.input("agenda-save", Input::Activate));
        assert_eq!(title(&ui, "meeting-next-2"), "Rescheduled");
        assert_eq!(ui.model().dock.agenda.query, "unmatched");
        assert!(ui.input("meeting-next-0", Input::Activate));
        assert!(ui.input("agenda-delete", Input::Activate));
        assert!(ui.input("agenda-confirm", Input::Activate));
        assert_eq!(title(&ui, "meeting-next-0"), "Synced");
        assert!(ui.node("meeting-next-2").is_none());
    }

    #[test]
    fn agenda_keys_step_switch_and_create_an_event() {
        use peel::{Input, Session};

        let mut model = Sidebar::fixture();
        let start = Date::new(2026, 5, 12).unwrap();
        model.dock.agenda.anchor = start;
        let mut ui = Session::new(model, 1280., 800.);
        let key = |ui: &mut Session<Sidebar>, ch| ui.character(ch, Some("agenda-new"));
        assert!(!ui.character('c', Some("draft")));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-month", Input::Activate));
        assert!(key(&mut ui, 'j'), "j must advance the calendar");
        assert_eq!(ui.model().dock.agenda.anchor, cal::shift_month(start, 1));
        assert!(key(&mut ui, 'k'));
        assert!(key(&mut ui, 'k'));
        assert_eq!(ui.model().dock.agenda.anchor, cal::shift_month(start, -1));
        assert!(key(&mut ui, 't'));
        assert_eq!(ui.model().dock.agenda.anchor, cal::now().date());
        assert!(key(&mut ui, 'w'));
        assert_eq!(ui.model().dock.agenda.mode, Mode::Week);
        assert!(key(&mut ui, 'c'));
        assert!(ui.node("task-title").is_none());
        let title = ui.take_focus().expect("event title");
        assert_eq!(title, "agenda-title");
        assert!(!ui.character('j', Some(title)));
        assert!(!ui.character('j', Some("agenda-save")));
        assert!(ui.input(title, Input::Edit("j".into())));
        let Some(Form::Event(f)) = &ui.model().dock.agenda.form else {
            panic!("expected an event");
        };
        assert_eq!(f.event.title, "j");
        assert!(ui.input("agenda-cancel", Input::Activate));
        assert!(key(&mut ui, 'd'));
        assert_eq!(ui.model().dock.agenda.mode, Mode::Day);
        assert!(key(&mut ui, 'm'));
        assert_eq!(ui.model().dock.agenda.mode, Mode::Month);
        assert!(ui.input("apps", Input::Activate));
        assert!(!ui.character('k', Some("apps-list")));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("agenda-meetings", Input::Activate));
        assert!(!key(&mut ui, 'c'));
    }

    #[test]
    fn agenda_keys_follow_the_users_active_bindings() {
        use peel::{Input, Session, Shortcut};
        let mut model = Sidebar::fixture();
        let start = Date::new(2026, 5, 12).unwrap();
        model.dock.agenda.anchor = start;
        use bruhs_models::logic::keybindings::default_keybindings;
        let mut rules = default_keybindings();
        for binding in &mut rules {
            match binding.command.as_str() {
                "calendar.next" => binding.key = "n".into(),
                "calendar.previous" => binding.key = "mod+b".into(),
                _ => {}
            }
        }
        model.keybindings = crate::dock::keyboard::Shortcuts::new(rules);
        let mut ui = Session::new(model, 1280., 800.);
        let previous = Shortcut::character('b', false, false);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-month", Input::Activate));
        assert!(!ui.character('j', None));
        assert!(ui.character('n', None));
        assert_eq!(ui.model().dock.agenda.anchor, cal::shift_month(start, 1));
        assert!(ui.shortcut(previous, Some("agenda-new")));
        assert_eq!(ui.model().dock.agenda.anchor, start);
        assert!(ui.character('c', None));
        assert!(!ui.shortcut(previous, Some("agenda-title")));
        assert!(!ui.character('n', None));
        assert_eq!(ui.model().dock.agenda.anchor, start);
    }

    #[test]
    fn agenda_week_hour_drafts_and_saves_pairing_in_place() {
        use peel::{Control, Input, Session};
        bruhs_ui::clock_format::set_for_test(true);
        let mut model = Sidebar::fixture();
        let date = Date::new(2026, 5, 12).unwrap();
        model.dock.agenda.anchor = date;
        model.dock.agenda.test_now = Some(EpochMs::new(instant(cal::at_hour(date, 10))).unwrap());
        let mut ui = Session::new(model, 1280., 800.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-week", Input::Activate));
        let slot = ui
            .nodes()
            .iter()
            .find_map(|node| {
                let Control::Button {
                    title,
                    style,
                    enabled: true,
                    ..
                } = &node.control
                else {
                    return None;
                };
                let name = style
                    .as_ref()
                    .and_then(|s| s.accessibility_label.as_deref())
                    .unwrap_or(title);
                (name == "Create event on Tuesday, May 12, 2026 at 14:00").then_some(node.key)
            })
            .expect("No accessible Tuesday 14:00 slot in Week");
        assert!(ui.input(slot, Input::Activate));
        let title = ui.take_focus().expect("event title focus");
        ui.input(title, Input::Activate);
        assert!(ui.model().dock.agenda.events.is_empty());
        assert!(ui.input(title, Input::Edit("Pairing".into())));
        assert!(ui.input(title, Input::Activate));
        let [event] = ui.model().dock.agenda.events.as_slice() else {
            panic!("expected exactly one saved event")
        };
        assert_eq!(event.title, "Pairing");
        assert_eq!(
            times(event),
            Some((cal::at_hour(date, 14), cal::at_hour(date, 15)))
        );
        assert!(ui.node(title).is_none());
    }

    #[test]
    fn agenda_week_numbers_follow_the_monday_in_each_sunday_first_row() {
        use peel::{Input, Session};
        let mut model = Sidebar::fixture();
        model.dock.agenda.anchor = Date::new(2027, 1, 3).unwrap();
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        let first = ui.node("week-0").expect("December 27 to January 2");
        assert_eq!(first.control.name(), "W53");
        assert!(first.bounds.width >= 23.);
        assert_eq!(ui.node("week-1").unwrap().control.name(), "W1");
        assert!(ui.input("calendar-week", Input::Activate));
        assert_eq!(
            ui.node("calendar-week-number").unwrap().control.name(),
            "W1"
        );
        assert!(ui.input("calendar-day", Input::Activate));
        assert_eq!(
            ui.node("calendar-week-number").unwrap().control.name(),
            "W1"
        );
        assert!(ui.input("calendar-prev", Input::Activate));
        assert_eq!(
            ui.node("calendar-week-number").unwrap().control.name(),
            "W53"
        );
    }

    #[test]
    fn agenda_title_edit_does_not_shorten_a_saved_multi_day_event() {
        let record = Appointment {
            id: "long".into(),
            title: "Before".into(),
            all_day: true,
            start_at: "2028-02-28T00:00:00".into(),
            end_at: "2028-03-02T00:00:00".into(),
            ..Default::default()
        };
        let mut form = EventForm::from(&record, false).unwrap();
        form.event.title = "After".into();
        let (saved, date) = form.prepare().unwrap();
        assert_eq!(saved.end_at, record.end_at);
        let mut agenda = Agenda {
            mode: Mode::Day,
            anchor: date,
            events: Arc::new(vec![saved]),
            ..Default::default()
        };
        for visible in [true, true, true, false] {
            agenda.refresh(false, &[]);
            assert_eq!(!agenda.rows.items().is_empty(), visible);
            agenda.anchor = agenda.anchor.succ().unwrap();
        }
    }

    #[test]
    fn agenda_title_edit_keeps_both_occurrences_of_a_repeated_hour() {
        let utc = DateTime::new(2026, 11, 1, 8, 30, 0)
            .unwrap()
            .assume_utc()
            .as_millis();
        let mut agenda = Agenda {
            anchor: wall(utc).unwrap().date(),
            mode: Mode::Month,
            ..Default::default()
        };
        let mut labels = vec![];
        for (i, (start, end)) in [
            (utc, utc + 900_000),
            (utc + 3_600_000, utc + 4_500_000),
            (utc, utc + 3_600_000),
        ]
        .into_iter()
        .enumerate()
        {
            let record = Appointment {
                id: i.to_string(),
                title: "Original".into(),
                start_at_ms: Some(start),
                end_at_ms: Some(end),
                ..Default::default()
            };
            let mut form = EventForm::from(&record, false).unwrap();
            labels.push(form.start.clone());
            form.event.title = "Changed".into();
            let (saved, _) = form.prepare().unwrap();
            assert_eq!(saved.start_at_ms, Some(start));
            assert_eq!(saved.end_at_ms, Some(end));
            Arc::make_mut(&mut agenda.events).push(saved);
        }
        #[cfg(target_os = "macos")]
        if std::env::var("TZ").as_deref() == Ok("America/Los_Angeles") {
            assert_eq!(labels, ["2026-11-01T01:30"; 3]);
        }
        agenda.refresh(false, &[]);
        assert_eq!(agenda.rows.items().len(), 3);
    }
}
