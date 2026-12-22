use super::*;
use bruhs_models::{planning_copy, Meeting};
use peel::{document, TextBuffer, TextSnapshot};
use std::{collections::HashMap, path::Path};

mod actions;
#[cfg(target_os = "macos")]
mod cards;
mod detail;
mod filing;
mod links;
pub(in crate::dock) use links::MeetingKey;
mod speakers;
mod tasks;

const READ: Key = "meeting-history-read";
const LIST: Key = "meeting-history";
const RELOAD: Key = "meeting-history-reload";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    All,
    FollowUps,
    Decisions,
}

impl Section {
    fn info(self) -> (Key, &'static str, &'static str) {
        match self {
            Self::All => ("meeting-all", "All meetings", icons::MIC),
            Self::FollowUps => ("meeting-follow-ups", "Follow ups", icons::SEND),
            Self::Decisions => ("meeting-decisions", "Decisions", icons::CHECK),
        }
    }

    fn empty(self) -> &'static str {
        match self {
            Self::All => "No saved meetings yet.",
            Self::FollowUps => planning_copy::FOLLOW_UPS_EMPTY,
            Self::Decisions => planning_copy::DECISIONS_EMPTY,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Command {
    Service(actions::Edit),
    Show(Section),
    File(filing::Change),
    Loaded(Result<Arc<Results>, ()>),
    Open(u64),
    Task(u64),
    TaskPage(bool),
    Summary,
    Decision(u64),
    Sources(Result<Arc<detail::Recording>, ()>),
    ShowTranscript,
    Speaker(speakers::Edit),
    Transcript(Result<Arc<detail::Recording>, ()>),
    Find(String),
    Step(bool),
    Close,
}

fn command(cmd: Command) -> Action {
    edit(Edit::History(cmd))
}

#[derive(Clone)]
struct Record {
    source: Arc<Meeting>,
    checkpoint: Result<Option<actions::Checkpoint>, ()>,
    started: f64,
    ended: Option<f64>,
    title: String,

    when: String,
}

pub(super) fn recorded_at(started: f64) -> String {
    let ms = EpochMs::saturating_from_f64(started).as_millis();
    wall(ms).map_or_else(String::new, |t| {
        format!(
            "{}  {}",
            t.format("%b %-d, %Y"),
            t.format(bruhs_ui::clock_format::pattern())
        )
    })
}
impl From<Meeting> for Record {
    fn from(m: Meeting) -> Self {
        let when = recorded_at(m.started_at_ms);
        Self {
            checkpoint: Ok(None),
            started: m.started_at_ms,
            ended: m.ended_at_ms,
            title: if m.title.trim().is_empty() {
                "Untitled meeting".into()
            } else {
                m.title.clone()
            },
            source: Arc::new(m),
            when,
        }
    }
}

impl std::ops::Deref for Record {
    type Target = Meeting;
    fn deref(&self) -> &Meeting {
        &self.source
    }
}

impl Record {
    fn document(&self) -> TextSnapshot {
        self.summary_text(false)
    }
    fn summary_text(&self, title_only: bool) -> TextSnapshot {
        let theme = appearance::theme();
        let mut text = TextBuffer::default();
        text.push_styled(
            &self.title,
            peel::TextStyle {
                size: 20,
                ..theme.heading
            },
        );
        text.push("\n");
        text.push_styled(&self.metadata(), theme.secondary);
        if title_only {
            return text.snapshot();
        }
        text.push_styled(
            "\n\nSummary",
            peel::TextStyle {
                size: 18,
                ..theme.heading
            },
        );
        if let Some(summary) = &self.summary {
            text.push("\n\n");
            text.push(&summary.tldr);
            if !summary.decisions.is_empty() {
                text.push_styled("\n\nDecisions", theme.heading);
                for decision in &summary.decisions {
                    text.push("\n");
                    text.push(decision);
                }
            }
            if !summary.action_items.is_empty() {
                text.push_styled("\n\nAction items", theme.heading);
                for action in &summary.action_items {
                    text.push("\n");
                    text.push(&action.text);
                    if let Some(due) = &action.due_hint {
                        text.push(" (");
                        text.push(due);
                        text.push(")");
                    }
                }
            }
            for topic in &summary.topics {
                text.push("\n\n");
                text.push_styled(&topic.title, theme.heading);
                for point in &topic.bullets {
                    text.push("\n");
                    text.push(point);
                }
            }
        } else {
            text.push("\n\nNo saved summary for this meeting.");
        }
        text.snapshot()
    }
}

#[derive(Clone)]
enum Link {
    Person(String),
    Meeting(Arc<Record>),
}

#[derive(Clone)]
pub(crate) struct Results {
    rows: Rows,
    links: Vec<Link>,
}

fn read(path: &Path, section: Section, now: f64, first: u64) -> Result<Arc<Results>, ()> {
    read_filtered(path, section, now, first, None)
}

fn read_filtered(
    path: &Path,
    section: Section,
    now: f64,
    first: u64,
    ids: Option<&HashSet<String>>,
) -> Result<Arc<Results>, ()> {
    let mut rows = Vec::new();
    let mut links = Vec::new();
    let mut add = |name: &str, detail: &str, link| {
        let id = first + rows.len() as u64;
        #[cfg(target_os = "macos")]
        let item = match (section, &link) {
            (Section::All, Link::Meeting(record)) => cards::recording(id, record),
            _ => Item::new(id, name).detail(detail),
        };
        #[cfg(not(target_os = "macos"))]
        let item = Item::new(id, name).detail(detail);
        rows.push(item);
        links.push(link);
    };
    match section {
        Section::FollowUps => {
            for item in library::follow_ups(path, now)? {
                if item.person_id.chars().any(char::is_control) {
                    return Err(());
                }
                add(&item.person_name, &item.text, Link::Person(item.person_id));
            }
        }
        Section::All => {
            let (mut meetings, actions) = actions::store::read(path)?;
            meetings.sort_by(|a, b| b.started_at_ms.total_cmp(&a.started_at_ms));
            for m in meetings
                .into_iter()
                .filter(|m| ids.is_none_or(|ids| ids.contains(&m.id)))
            {
                let entry = actions.record(m);
                add(&entry.title, &entry.when, Link::Meeting(Arc::clone(&entry)));
            }
        }
        Section::Decisions => {
            let (meetings, actions) = actions::store::read(path)?;
            let decisions = bruhs_models::recent_decisions(&meetings, now);
            let recent: HashSet<_> = decisions
                .iter()
                .map(|item| item.meeting_id.as_str())
                .collect();
            let records: HashMap<_, _> = meetings
                .into_iter()
                .filter(|m| recent.contains(m.id.as_str()))
                .map(|m| (m.id.clone(), actions.record(m)))
                .collect();
            for item in decisions {
                let entry = records.get(&item.meeting_id).ok_or(())?;
                add(&item.text, &entry.title, Link::Meeting(Arc::clone(entry)));
            }
        }
    }
    let rows = Rows::new(rows).map_err(|_| ())?;
    #[cfg(target_os = "macos")]
    let rows = cards::decorate(rows, section);
    Ok(Arc::new(Results { rows, links }))
}

#[derive(Default)]
pub(super) struct History {
    pub section: Option<Section>,
    in_folder: bool,
    filing: Option<filing::Filing>,
    result: Option<Result<Arc<Results>, ()>>,
    next: u64,
    pub summary: Option<detail::Detail>,
    pending: Option<links::Destination>,
}

impl History {
    pub(super) fn clear(&mut self, cx: &mut Context<Action>) {
        if self.section.take().is_some() || self.in_folder {
            self.in_folder = false;
            self.filing = None;
            cx.cancel(READ);
            cx.cancel(detail::SOURCES);
            cx.cancel(detail::LOAD);
            cx.cancel(actions::INSPECT);
            self.pending = None;
            self.result = None;
            self.summary = None;
        }
    }

    pub(super) fn title(&self) -> Option<&'static str> {
        self.section.map(|s| s.info().1)
    }

    pub(super) fn button(&self, section: Section) -> View<Action> {
        let (key, label, icon) = section.info();
        appearance::controls().sidebar_action(
            key,
            label,
            icon,
            command(Command::Show(section)),
            self.section == Some(section),
        )
    }

    pub(super) fn compact(&self) -> View<Action> {
        appearance::controls().segmented(
            "meeting-views",
            appearance::theme().surface,
            [Section::All, Section::FollowUps, Section::Decisions].map(|s| {
                let (key, title, _) = s.info();
                (
                    key,
                    if s == Section::All { "All" } else { title },
                    command(Command::Show(s)),
                    self.section == Some(s),
                )
            }),
        )
    }

    pub(super) fn view(&self) -> Option<View<Action>> {
        let section = self.section?;
        let hint = |key, value| {
            label(key, value)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    centered: true,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(46)
        };
        let content = match &self.result {
            None => hint("meeting-history-loading", "Reading saved workspace…"),
            Some(Err(())) => hint(
                "meeting-history-error",
                "Couldn’t read the saved workspace. Check the file and try again.",
            ),
            Some(Ok(data)) => {
                if let Some(first) = data.rows.items().first() {
                    list_box(LIST, section.info().1, data.rows.clone(), |id| {
                        command(Command::Open(id))
                    })
                    .initial_selection(first.id)
                } else {
                    column([
                        spacer(),
                        heading("meeting-history-empty", section.empty()).height(32),
                        hint(
                            "meeting-history-hint",
                            if section == Section::All {
                                "Meetings appear here after they’re saved."
                            } else {
                                "They come from meeting summaries of the last two weeks."
                            },
                        ),
                        spacer(),
                    ])
                }
            }
        };
        Some(
            column([
                row([
                    label("meeting-history-source", "Saved workspace").height(28),
                    spacer(),
                    button(RELOAD, "Reload", command(Command::Show(section)))
                        .enabled(self.result.is_some())
                        .width(80),
                ])
                .height(30),
                content,
            ])
            .gap(6),
        )
    }

    pub(super) fn preview(&mut self, meeting: Meeting, cx: &mut Context<Action>) {
        self.summary = Some(detail::Detail::new(Arc::new(Record::from(meeting)), 0));
        cx.focus("meeting-summary");
    }
    pub(super) fn restore_focus(&self, cx: &mut Context<Action>) {
        if let Some(summary) = &self.summary {
            summary.restore_focus(cx);
        }
    }
    pub(super) fn recording(&self, row: u64) -> Option<(&str, f64)> {
        let detail = self
            .summary
            .as_ref()
            .filter(|detail| detail.row == row && detail.panel.is_none())?;
        Some((&detail.record.id, detail.record.started))
    }
    pub(super) fn dialog(&self, bounds: Rect, writable: bool) -> Option<Dialog<Action>> {
        let summary = self.summary.as_ref()?;
        if let Some(dialog) = summary.deletion_dialog(bounds) {
            return Some(dialog);
        }
        if let Some(filing) = &self.filing {
            return Some(filing.dialog(bounds));
        }
        if summary.saved && summary.panel.is_none() {
            return None;
        }
        let dismiss = command(Command::Close);
        let width = (bounds.width - 24.).clamp(0., 760.);
        let height = (bounds.height - 24.).clamp(0., 640.);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: summary.view(width < 460., writable),
            dismiss,
        })
    }
}

impl Sidebar {
    pub(in crate::dock) fn open_saved_meeting(
        &mut self,
        id: &str,
        started: Option<f64>,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        self.open_meeting_destination(
            links::Destination {
                id: id.to_owned(),
                started,
                passage: None,
            },
            cx,
        )
    }
    pub(in crate::dock) fn open_meeting_result(
        &mut self,
        key: &str,
        passage: Option<&str>,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        self.open_meeting_destination(links::Destination::from_search(key, passage)?, cx)
    }
    fn open_meeting_destination(
        &mut self,
        target: links::Destination,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if self.dock.open() || !self.dock.library.available() {
            return Err("This meeting is no longer available.".into());
        }
        self.show_agenda(true, false, cx);
        self.dock.agenda.history.pending = Some(target);
        Ok(())
    }

    pub(in crate::dock) fn refresh_recording_history(&mut self, cx: &mut Context<Action>) {
        if self.dock.agenda.history.section == Some(Section::All) {
            self.edit_history(Command::Show(Section::All), cx);
        } else {
            cx.focus("meeting-record");
        }
    }
    pub(super) fn edit_history(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if let Command::Service(event) = cmd {
            self.meeting_service(event, cx);
            return;
        }
        let modal = self.dock.open();
        let allowed = self.local_writable()
            && self.workspace_copy.is_none()
            && self.dock.agenda.form.is_none()
            && !self.dock.agenda.viewing_note();
        let library = &self.dock.library;
        let service = library
            .source
            .as_deref()
            .zip(library.speaker_host.as_ref())
            .filter(|_| allowed);
        let a = &mut self.dock.agenda;
        let now = a.planning_now().as_f64();
        if a.link.blocked() || a.link.editing() {
            return;
        }
        if a.history
            .summary
            .as_ref()
            .is_some_and(|d| d.confirming_delete())
        {
            return;
        }
        if let Command::File(change) = cmd {
            self.file_meeting(change, cx);
            return;
        }
        if matches!(cmd, Command::Show(_) | Command::Open(_)) && !modal {
            a.dismiss_note_page(cx);
        }
        let viewing_note = a.viewing_note();
        let h = &mut a.history;
        if h.filing.is_some() {
            return;
        }
        if let Some(detail) = &mut h.summary {
            if let Command::Speaker(edit) = cmd {
                if detail.services.busy {
                    return;
                }
                let before = detail.record.clone();
                detail.edit_speaker(edit, service, cx);
                let after = detail.record.clone();
                h.replace_meeting(&before, &after);
                return;
            }
            if detail.panel.is_some() {
                if matches!(cmd, Command::Close) {
                    detail.edit_speaker(speakers::Edit::Back, service, cx)
                }
                return;
            }
            detail.speakers_enabled = service.is_some();
        }
        if matches!(cmd, Command::Show(_)) && !modal {
            h.clear(cx);
        }
        match cmd {
            Command::TaskPage(forward) if a.form.is_none() => h.page_tasks(forward, cx),
            Command::Task(key) if a.form.is_none() => self.follow_meeting_task(key, cx),
            Command::Close if h.summary.is_some() => {
                cx.cancel(detail::SOURCES);
                cx.cancel(detail::LOAD);
                cx.cancel(actions::INSPECT);
                if a.form.is_some() || viewing_note {
                    h.summary = None;
                    cx.focus("note-recording");
                    return;
                }
                if let Some(detail) = h.summary.take() {
                    h.close_row(&detail, a.folders.compact, cx);
                }
            }
            Command::Decision(key) if a.form.is_none() => {
                if let (Some(detail), Some(path)) = (&mut h.summary, &self.dock.library.source) {
                    detail.decision(key, path, cx);
                }
            }
            Command::ShowTranscript if h.summary.is_some() => {
                if let (Some(detail), Some(path)) = (&mut h.summary, &self.dock.library.source) {
                    detail.show(path, cx);
                }
            }
            cmd if h.summary.is_some() => {
                if let Some(detail) = &mut h.summary {
                    detail.update(cmd, cx);
                }
            }
            Command::Show(section) if !modal => {
                let Some(path) = self.dock.library.source.clone() else {
                    return;
                };
                if a.current_folder().is_some() {
                    a.leave_folder();
                    a.refresh(true, &self.dock.board.items);
                }
                let h = &mut a.history;
                h.clear(cx);
                h.section = Some(section);
                let first = h.next;
                cx.latest(READ, move || {
                    command(Command::Loaded(read(&path, section, now, first)))
                });
                cx.focus(section.info().0);
            }
            Command::Loaded(result)
                if (h.section.is_some() || h.in_folder) && h.result.is_none() =>
            {
                let count = result.as_ref().map_or(0, |r| r.links.len());
                h.next += count as u64;
                h.result = Some(result);
                if let Some(links::Destination {
                    id,
                    started,
                    passage,
                }) = h.pending.take().filter(|_| !modal)
                {
                    let entry = h
                        .result
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .and_then(|data| {
                            data.links
                                .iter()
                                .enumerate()
                                .find_map(|(i, link)| match link {
                                    Link::Meeting(m)
                                        if m.id == id
                                            && started.is_none_or(|time| m.started == time) =>
                                    {
                                        Some((data.rows.items()[i].id, Arc::clone(m)))
                                    }
                                    _ => None,
                                })
                        });
                    if let Some((row, record)) = entry {
                        let mut detail = h.with_tasks(record, row, &self.dock.board.items);
                        if let (Some(passage), Some(path)) = (passage, &self.dock.library.source) {
                            detail.reveal(passage, path, cx);
                        } else {
                            cx.focus("meeting-summary");
                        }
                        detail.inspect_entry(library, allowed, cx);
                        h.summary = Some(detail);
                        return;
                    }
                    cx.announce("This meeting is no longer available.");
                }
                if !modal && !h.in_folder {
                    cx.focus(if count > 0 { LIST } else { RELOAD });
                }
            }
            Command::Open(id) if !modal => {
                let Some(Ok(data)) = &h.result else { return };
                let Some(i) = data.rows.position(id) else {
                    return;
                };
                match &data.links[i] {
                    Link::Person(id) => {
                        let id = id.clone();
                        if self.open_library_record(Page::People, &id, cx).is_err() {
                            cx.focus(RELOAD);
                        }
                    }
                    Link::Meeting(record) => {
                        let mut detail =
                            h.with_tasks(Arc::clone(record), id, &self.dock.board.items);
                        detail.inspect_entry(library, allowed, cx);
                        h.summary = Some(detail);
                        cx.focus("meeting-summary");
                    }
                }
            }
            _ => {}
        }
    }
}
