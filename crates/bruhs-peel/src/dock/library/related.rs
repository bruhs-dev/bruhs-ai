use super::*;
use bruhs_models::people_copy as copy;
use bruhs_ui::{calendar, clock_format};

pub(super) const READ: Key = "people-related-read";
const BACK: Key = "people-related-back";
const LIST: Key = "people-related-list";
const OPEN: Key = "people-related";

#[derive(Clone)]
pub(crate) enum Command {
    Show(u64),
    Loaded(u64, Result<Arc<Vec<Record>>, ()>),
    Open(u64),
    Back,
}

fn event(command: Command) -> Action {
    edit(Edit::Related(command))
}

pub(crate) struct Record {
    page: Page,
    id: String,
    title: String,
    detail: String,
}

pub(super) struct Detail {
    key: u64,
    rows: Rows,
    records: Option<Result<Arc<Vec<Record>>, ()>>,
}

fn dated(kind: &str, ms: i64) -> String {
    calendar::wall_clock_from_instant(ms, calendar::local_offset_minutes_east).map_or_else(
        || kind.into(),
        |date| {
            format!(
                "{kind} · {} · {}",
                date.format("%b %-d, %Y"),
                date.format(clock_format::pattern())
            )
        },
    )
}

pub(super) fn collect(
    person: &PersonProfile,
    meetings: &[bruhs_models::Meeting],
    conversations: &[bruhs_models::InboxConversation],
) -> Vec<Record> {
    let mut records = Vec::new();
    for meeting in bruhs_models::person_meetings(person, meetings) {
        records.push(Record {
            page: Page::Meetings,
            id: meeting.id.clone(),
            title: if meeting.title.trim().is_empty() {
                copy::UNTITLED_MEETING.into()
            } else {
                meeting.title.clone()
            },
            detail: dated(
                "Meeting",
                bruhs_models::EpochMs::saturating_from_f64(meeting.started_at_ms).as_millis(),
            ),
        });
    }
    for conversation in bruhs_models::person_conversations(&person.id, conversations) {
        records.push(Record {
            page: Page::Inbox,
            id: conversation.id.clone(),
            title: conversation.subject.clone(),
            detail: dated(
                if conversation.needs_reply() {
                    "Inbox · Reply due"
                } else {
                    "Inbox"
                },
                conversation.updated_at_ms,
            ),
        });
    }
    records
}

pub(super) fn button_for(key: u64) -> View<Action> {
    button(OPEN, "Related records", event(Command::Show(key)))
}

pub(super) fn back() -> Action {
    event(Command::Back)
}

impl Detail {
    pub(super) fn view(&self, name: &str) -> View<Action> {
        let body = match &self.records {
            None => label(
                "people-related-status",
                "Reading saved meetings and conversations…",
            ),
            Some(Err(())) => label(
                "people-related-status",
                "Couldn’t verify linked records. Refresh People and try again.",
            ),
            Some(Ok(records)) if records.is_empty() => label(
                "people-related-status",
                "No saved meetings or conversations for this person.",
            ),
            Some(Ok(_)) => list_box(
                LIST,
                "Meetings and conversations",
                self.rows.clone(),
                |key| event(Command::Open(key)),
            ),
        };
        column([
            button(BACK, "Back to profile", back()).height(34),
            heading(
                "people-related-title",
                format!("Meetings and conversations with {name}"),
            )
            .height(30),
            body,
        ])
        .gap(8)
    }
}

impl Sidebar {
    pub(super) fn related_event(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if self.dock.open() && !matches!(cmd, Command::Loaded(..)) {
            return;
        }
        let state = &mut self.dock.library.people;
        let Some(person) = state.selected_person() else {
            return;
        };
        match cmd {
            Command::Show(key) if state.selected_key() == Some(key) && state.related.is_none() => {
                let Some(path) = self.dock.library.source.clone() else {
                    return;
                };
                let Some(person) = state.people.iter().find(|p| p.id == person.id).cloned() else {
                    return;
                };
                state.related = Some(Detail {
                    key,
                    rows: Rows::default(),
                    records: None,
                });
                cx.latest(READ, move || {
                    event(Command::Loaded(
                        key,
                        load::related(&path, &person).map(Arc::new),
                    ))
                });
                cx.focus(BACK);
            }
            Command::Loaded(key, result) if state.selected_key() == Some(key) => {
                let Some(detail) = state
                    .related
                    .as_mut()
                    .filter(|view| view.key == key && view.records.is_none())
                else {
                    return;
                };
                if let Ok(records) = &result {
                    detail.rows = people::contact_rows(records.iter().map(|record| {
                        state.next_key += 1;
                        Item::new(state.next_key, record.title.as_str())
                            .detail(record.detail.as_str())
                    }));
                    if let Some(first) = detail.rows.items().first() {
                        cx.select(LIST, first.id);
                        cx.focus(LIST);
                    }
                }
                detail.records = Some(result);
            }
            Command::Open(key) => {
                let source = person.id.clone();
                let Some(detail) = state.related.as_ref() else {
                    return;
                };
                let Some(index) = detail.rows.position(key) else {
                    return;
                };
                let Some(Ok(records)) = &detail.records else {
                    return;
                };
                let Some(record) = records.get(index) else {
                    return;
                };
                let page = record.page;
                let id = record.id.clone();
                if bruhs_models::ids::validate_id(&id).is_err() {
                    cx.announce("Invalid saved record ID.");
                    return;
                }
                let result = match page {
                    Page::Meetings => self.open_saved_meeting(&id, None, cx),
                    Page::Inbox => self.open_local_record(&id, cx),
                    _ => return,
                };
                match result {
                    Ok(()) => self.dock.library.return_person = Some((page, source)),
                    Err(error) => cx.announce(&error),
                }
            }
            Command::Back if state.related.take().is_some() => {
                cx.cancel(READ);
                cx.focus(OPEN);
            }
            _ => {}
        }
    }
}
