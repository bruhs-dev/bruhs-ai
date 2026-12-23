use super::*;
use crate::speakers::{linkable, valid_id, valid_label, SpeakerChange, SpeakerHost, SpeakerReview};
use bruhs_models::{person_matches_query, MeetingStatus, PersonProfile, SpeakerIdentity};
use detail::Recording;
use std::sync::atomic::{AtomicU64, Ordering};

mod store;
mod view;

pub(super) const OPEN: Key = "meeting-speakers";
const LIST: Key = "speaker-list";
const NAME: Key = "speaker-name";
const LINK: Key = "speaker-link";
const SEARCH: Key = "speaker-search";
const PEOPLE: Key = "speaker-people";
const READ_PEOPLE: Key = "speaker-read-people";
const BACK: Key = "speaker-back";
type Contacts = Arc<[Arc<PersonProfile>]>;

#[derive(Clone)]
pub(crate) enum Edit {
    Open,
    Select(u64),
    Label(String),
    Rename,
    Link,
    Contacts(Result<Contacts, ()>),
    Filter(String),
    Choose(u64),
    Confirm,
    Saved(u64, Result<Arc<Meeting>, &'static str>),
    Back,
}

fn event(edit: Edit) -> Action {
    command(Command::Speaker(edit))
}

struct Choice {
    id: String,
    label: String,
    sample: String,
    can_rename: bool,
}

fn next_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn member(recording: &Recording, id: &str) -> bool {
    valid_id(id) && (linkable(id) || recording.meeting.speakers.iter().any(|sp| sp.id == id))
}

pub(super) fn available(data: &Recording) -> bool {
    let m = &data.meeting;
    let mut unique = HashSet::new();
    m.status != MeetingStatus::Live
        && valid_id(&m.id)
        && m.speakers.iter().all(|s| unique.insert(&s.id))
        && data
            .segments
            .iter()
            .filter_map(|s| s.speaker_id.as_deref())
            .any(|id| member(data, id))
}

#[derive(PartialEq, Eq)]
enum Page {
    Speakers,
    Name,
    Loading,
    People,
    Review,
}

pub(super) struct Panel {
    data: Arc<Recording>,
    choices: Vec<Choice>,
    rows: Rows,
    selection: usize,
    page: Page,
    label: String,
    contacts: Contacts,
    query: String,
    matches: Vec<usize>,
    people: Rows,
    review: Option<Arc<PersonProfile>>,
    error: Option<&'static str>,
    saving: Option<u64>,
}

pub(super) enum Outcome {
    Stay,
    Close,
    Updated(Arc<Meeting>),
}

impl Panel {
    pub(super) fn open(data: Arc<Recording>, cx: &mut Context<Action>) -> Option<Self> {
        if !available(&data) {
            return None;
        }
        let mut unique = HashSet::new();
        let mut choices = Vec::new();
        let mut items = Vec::new();
        for segment in data.segments.iter() {
            let Some(id) = segment.speaker_id.as_deref() else {
                continue;
            };
            if !unique.insert(id) || !member(&data, id) {
                continue;
            }
            let speakers = &data.meeting.speakers;
            let current = speakers.iter().find(|s| s.id == id);
            let label = SpeakerIdentity::resolve(Some(id), speakers).display;
            let sample = format!(
                "{}  {}",
                segment.time_label(),
                segment
                    .text
                    .split_whitespace()
                    .take(20)
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            let name = if current.is_some_and(|s| s.person_id.is_some()) {
                format!("{label} · Linked")
            } else {
                label.clone()
            };
            items.push(Item::new(next_key(), name).detail(sample.clone()));
            choices.push(Choice {
                id: id.to_owned(),
                label,
                sample,
                can_rename: current.is_some(),
            });
        }
        let rows = library::contact_rows(items);
        cx.select(LIST, rows.items().first()?.id);
        cx.focus(LIST);
        Some(Self {
            data,
            choices,
            rows,
            selection: 0,
            page: Page::Speakers,
            label: String::new(),
            contacts: Arc::default(),
            query: String::new(),
            matches: Vec::new(),
            people: Rows::default(),
            review: None,
            error: None,
            saving: None,
        })
    }

    fn selected(&self) -> &Choice {
        &self.choices[self.selection]
    }

    fn filter(&mut self, cx: &mut Context<Action>) {
        self.matches.clear();
        let items = self.contacts.iter().enumerate().filter_map(|(i, p)| {
            if !person_matches_query(p, &self.query) {
                return None;
            }
            self.matches.push(i);
            Some(Item::new(next_key(), p.display_name.as_str()).detail(p.id.clone()))
        });
        self.people = library::contact_rows(items);
        if let Some(first) = self.people.items().first() {
            cx.select(PEOPLE, first.id)
        }
    }

    fn name_focus(&self) -> Key {
        if self.selected().can_rename {
            NAME
        } else {
            LINK
        }
    }

    fn save(
        &mut self,
        change: SpeakerChange,
        service: Option<(&Path, &Arc<dyn SpeakerHost>)>,
        cx: &mut Context<Action>,
    ) {
        let Some((path, host)) = service else {
            self.fail("This workspace is read-only.", cx);
            return;
        };
        let path = path.to_owned();
        let host = host.clone();
        let review = SpeakerReview {
            before: self.data.meeting.clone(),
            segments: self.data.segments.clone(),
            speaker_id: self.selected().id.clone(),
            change,
        };
        let token = next_key();
        if cx.submit("meeting-speaker-write", move || {
            event(Edit::Saved(
                token,
                store::save(&path, host.as_ref(), &review),
            ))
        }) {
            self.saving = Some(token);
            self.error = None;
            cx.focus("speaker-saving");
        } else {
            self.fail("A speaker change is still saving.", cx);
        }
    }

    fn fail(&mut self, message: &'static str, cx: &mut Context<Action>) {
        self.error = Some(message);
        cx.announce(message);
        cx.focus(if self.page == Page::Name {
            self.name_focus()
        } else {
            BACK
        });
    }

    pub(super) fn update(
        &mut self,
        edit: Edit,
        service: Option<(&Path, &Arc<dyn SpeakerHost>)>,
        cx: &mut Context<Action>,
    ) -> Outcome {
        if let Some(token) = self.saving {
            if let Edit::Saved(id, result) = edit {
                if id == token {
                    self.saving = None;
                    match result {
                        Ok(m) => return Outcome::Updated(m),
                        Err(message) => self.fail(message, cx),
                    }
                }
            }
            return Outcome::Stay;
        }
        match edit {
            Edit::Back => {
                self.error = None;
                match self.page {
                    Page::Speakers => return Outcome::Close,
                    Page::Name => {
                        self.page = Page::Speakers;
                        cx.select(LIST, self.rows.items()[self.selection].id);
                        cx.focus(LIST);
                    }
                    Page::People | Page::Loading => {
                        cx.cancel(READ_PEOPLE);
                        self.page = Page::Name;
                        cx.focus(LINK);
                    }
                    Page::Review => {
                        self.review = None;
                        self.page = Page::People;
                        cx.focus(SEARCH);
                    }
                }
            }
            Edit::Select(key) if self.page == Page::Speakers => {
                let Some(index) = self.rows.position(key) else {
                    return Outcome::Stay;
                };
                self.selection = index;
                self.label = self.selected().label.clone();
                self.page = Page::Name;
                cx.focus(self.name_focus());
            }
            Edit::Label(value) if self.page == Page::Name && self.selected().can_rename => {
                self.label = value;
                self.error = None;
            }
            Edit::Rename if self.page == Page::Name && self.selected().can_rename => {
                if valid_label(&self.label) && self.label.trim() != self.selected().label {
                    self.save(
                        SpeakerChange::Rename(self.label.trim().to_string()),
                        service,
                        cx,
                    );
                }
            }
            Edit::Link
                if self.page == Page::Name
                    && linkable(&self.selected().id)
                    && self.label == self.selected().label =>
            {
                let Some((path, _)) = service else {
                    return Outcome::Stay;
                };
                self.page = Page::Loading;
                self.error = None;
                let path = path.to_owned();
                cx.latest(READ_PEOPLE, move || {
                    event(Edit::Contacts(store::contacts(&path)))
                });
                cx.focus(BACK);
            }
            Edit::Contacts(result) if self.page == Page::Loading => match result {
                Ok(contacts) => {
                    self.contacts = contacts;
                    self.query.clear();
                    self.filter(cx);
                    self.page = Page::People;
                    cx.focus(SEARCH);
                }
                Err(()) => {
                    self.page = Page::Name;
                    self.fail("Couldn’t read your contacts. Reload People and retry.", cx);
                }
            },
            Edit::Filter(query) if self.page == Page::People => {
                self.query = query;
                self.filter(cx);
            }
            Edit::Choose(key) if self.page == Page::People => {
                let Some(index) = self.people.position(key) else {
                    return Outcome::Stay;
                };
                let target = &self.contacts[self.matches[index]];
                if self.data.meeting.speakers.iter().any(|s| {
                    s.id == self.selected().id
                        && s.person_id.as_ref() == Some(&target.id)
                        && s.label == target.display_name
                }) {
                    self.fail("This speaker is already linked to that profile.", cx);
                    return Outcome::Stay;
                }
                self.review = Some(target.clone());
                self.page = Page::Review;
                self.error = None;
                cx.focus(BACK);
            }
            Edit::Confirm if self.page == Page::Review => {
                if let Some(p) = self.review.clone() {
                    self.save(SpeakerChange::Link(p), service, cx)
                }
            }
            _ => {}
        }
        Outcome::Stay
    }
}

#[cfg(test)]
mod tests;
