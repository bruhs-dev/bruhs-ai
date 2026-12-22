use super::*;
use bruhs_models::{
    people_copy as copy, people_page, people_page_count, people_page_of, person_matches_query,
    ObservationKind, PEOPLE_PAGE_SIZE,
};
use peel::{document, input, TextBuffer, TextSnapshot};
use std::cmp::Reverse;

pub(super) mod create;
mod service;
pub use service::{PeopleHost, PersonChange};

#[derive(Default)]
pub(crate) struct Metadata {
    pub(super) suggestions: std::collections::HashMap<String, Vec<String>>,
    pub(super) redirects: std::collections::HashMap<String, String>,
    pub(super) pending: std::collections::HashSet<String>,
}

impl Metadata {
    pub(super) fn resolve<'a>(&'a self, mut id: &'a str) -> Option<&'a str> {
        for _ in 0..=self.redirects.len() {
            match self.redirects.get(id) {
                Some(target) if !target.trim().is_empty() => id = target,
                Some(_) => return None,
                None => return Some(id),
            }
        }
        None
    }
}

const SEARCH: Key = "people-search";
const LIST: Key = "people-list";
const BACK: Key = "people-back";
const PROFILE: Key = "people-profile";

#[derive(Clone)]
pub(crate) enum Edit {
    Search(String),
    Clear,
    Filter(usize),
    Next(bool),
    Open(u64),
    Back,
}

fn change(event: Edit) -> Action {
    super::edit(super::Edit::People(event))
}

const FILTERS: [(Key, &str); 4] = [
    ("people-all", "All people"),
    ("people-tracked", "Tracked"),
    ("people-not-tracked", "Not tracked"),
    ("people-voice", "Voice enrolled"),
];

fn includes(filter: usize, person: &PersonProfile) -> bool {
    match filter {
        0 => true,
        1 => person.tracked,
        2 => !person.tracked,
        3 => person.voice_embedding.is_some(),
        _ => false,
    }
}

fn observation_label(kind: ObservationKind) -> &'static str {
    match kind {
        ObservationKind::Topic => "Topics",
        ObservationKind::Decision => "Decisions",
        ObservationKind::ActionItemOwner => "Action items",
        ObservationKind::Tone => "Tone",
        ObservationKind::Quote => "Quotes",
    }
}

pub(super) fn person_detail<'a>(
    person: &'a PersonProfile,
    profiles: &'a Relationships,
) -> Option<&'a str> {
    profiles
        .get(&person.id)
        .and_then(|profile| {
            [&profile.company, &profile.email, &profile.role]
                .into_iter()
                .find(|v| !v.trim().is_empty())
        })
        .or_else(|| person.aliases.first())
        .map(String::as_str)
}

pub(in crate::dock) fn contact_rows(items: impl IntoIterator<Item = Item>) -> Rows {
    Rows::new(items)
        .expect("unique people row keys")
        .with_cells(52, |item, theme| {
            column([
                label("person-name", item.label.as_ref())
                    .control_style(ControlStyle {
                        text: theme.body,
                        ..Default::default()
                    })
                    .height(21),
                label("person-summary", item.detail.as_deref().unwrap_or_default())
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        ..Default::default()
                    })
                    .height(19),
            ])
            .padding(6)
        })
}

fn profile_text(
    person: &PersonProfile,
    profiles: &Relationships,
    metadata: &Metadata,
) -> TextSnapshot {
    let theme = appearance::theme();
    let mut text = TextBuffer::default();
    text.push_styled(&person.display_name, theme.heading);
    text.push(if person.tracked {
        "\nTracked"
    } else {
        "\nNot tracked"
    });
    if person.voice_embedding.is_some() {
        text.push(", voice enrolled");
    }
    text.push("\n\n");
    if let Some(suggestions) = metadata.suggestions.get(&person.id) {
        text.push_styled(copy::FOLLOW_UPS_HEADING, theme.heading);
        for suggestion in suggestions {
            text.push("\n• ");
            text.push(suggestion);
        }
        text.push("\n\n");
    }
    if let Some(profile) = profiles.get(&person.id) {
        for (name, value) in [
            ("Company", &profile.company),
            ("Role", &profile.role),
            ("Email", &profile.email),
            ("Phone", &profile.phone),
            ("Location", &profile.location),
            ("Notes", &profile.notes),
        ] {
            if !value.trim().is_empty() {
                text.push_styled(name, theme.heading);
                text.push("\n");
                text.push(value);
                text.push("\n\n");
            }
        }
        if !profile.items.is_empty() {
            text.push_styled("Activity", theme.heading);
            for item in &profile.items {
                text.push("\n");
                text.push(item.kind.label());
                if item.completed_at_ms.is_some() {
                    text.push(", completed");
                }
                text.push(": ");
                text.push(&item.text);
            }
            text.push("\n\n");
        }
    }
    text.push_styled(copy::ALIASES_HEADING, theme.heading);
    text.push("\n");
    if person.aliases.is_empty() {
        text.push(copy::ALIASES_EMPTY);
    } else {
        text.push(&person.aliases.join(", "));
    }
    let mut observations: Vec<_> = person.observations.iter().collect();
    observations.sort_by_key(|item| (observation_label(item.kind), Reverse(item.created_at)));
    let mut last = None;
    for item in observations {
        let kind = observation_label(item.kind);
        if last != Some(kind) {
            text.push("\n\n");
            text.push_styled(kind, theme.heading);
            last = Some(kind);
        }
        text.push("\n");
        text.push(&item.text);
    }
    text.snapshot().start_at_top(true)
}

#[derive(Default)]
pub(super) struct State {
    pub(super) people: Vec<Arc<PersonProfile>>,
    pub(super) metadata: Arc<Metadata>,
    pub(super) draft: create::Draft,
    filter: usize,
    counts: [usize; 4],
    query: String,
    matches: Vec<usize>,
    page: usize,
    rows: Rows,
    pub(super) next_key: u64,
    pub(super) related: Option<related::Detail>,
    selected_row: Option<usize>,
    profile: Option<TextSnapshot>,
    pub(super) profiles: Relationships,
}

impl State {
    pub(super) fn load(&mut self, content: Arc<Content>, cx: &mut Context<Action>) {
        self.dismiss_receipt();
        self.replace_directory(content, cx);
        cx.focus(if self.profile.is_some() { BACK } else { SEARCH });
    }

    fn replace_directory(&mut self, content: Arc<Content>, cx: &mut Context<Action>) {
        let Content::People(people, profiles, metadata) = content.as_ref() else {
            return;
        };
        let previous = self
            .selected_row
            .map(|slot| self.people[self.visible()[slot]].id.clone());
        self.related = None;
        self.metadata = metadata.clone();
        self.profiles = profiles.clone();
        self.people.clone_from(people);
        self.people.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        self.counts = std::array::from_fn(|filter| {
            self.people.iter().filter(|p| includes(filter, p)).count()
        });
        self.filter_people();
        self.selected_row = previous.and_then(|id| {
            let position = self
                .matches
                .iter()
                .position(|&index| self.people[index].id == id)?;
            self.page = people_page_of(position);
            Some(position % PEOPLE_PAGE_SIZE)
        });
        if self.profile.is_some() {
            self.profile = self.selected_row.map(|slot| {
                profile_text(
                    &self.people[self.visible()[slot]],
                    &self.profiles,
                    &self.metadata,
                )
            });
        }
        self.refresh_rows(cx);
    }

    pub(super) fn open_person(&mut self, id: &str, cx: &mut Context<Action>) -> bool {
        let Some(id) = self.metadata.resolve(id) else {
            return false;
        };
        let Some(index) = self.people.iter().position(|person| person.id == id) else {
            return false;
        };
        self.related = None;
        let position = match self.matches.iter().position(|&i| i == index) {
            Some(position) => position,
            None => {
                self.query.clear();
                self.filter = 0;
                self.filter_people();
                index
            }
        };
        self.page = people_page_of(position);
        self.selected_row = Some(position % PEOPLE_PAGE_SIZE);
        self.profile = Some(profile_text(
            &self.people[index],
            &self.profiles,
            &self.metadata,
        ));
        self.refresh_rows(cx);
        cx.focus(PROFILE);
        true
    }

    pub(super) fn selected_person(&self) -> Option<&PersonProfile> {
        self.profile.as_ref()?;
        let index = *self.visible().get(self.selected_row?)?;
        self.people.get(index).map(AsRef::as_ref)
    }

    pub(super) fn relationship(&self, id: &str) -> Option<Arc<bruhs_models::RelationshipProfile>> {
        self.profiles.get(id).cloned()
    }

    fn filter_people(&mut self) {
        self.matches.clear();
        self.matches.extend(
            self.people
                .iter()
                .enumerate()
                .filter_map(|(index, person)| {
                    (includes(self.filter, person) && person_matches_query(person, &self.query))
                        .then_some(index)
                }),
        );
    }

    fn visible(&self) -> &[usize] {
        people_page(&self.matches, self.page)
    }

    pub(super) fn selected_key(&self) -> Option<u64> {
        self.rows
            .items()
            .get(self.selected_row?)
            .map(|item| item.id)
    }

    fn refresh_rows(&mut self, cx: &mut Context<Action>) {
        self.page = self.page.min(people_page_count(self.matches.len()) - 1);
        let mut key = self.next_key;
        self.rows = contact_rows(self.visible().iter().map(|&index| {
            key += 1;
            let person = &self.people[index];
            let mut detail = if person.tracked {
                "Tracked"
            } else {
                "Not tracked"
            }
            .to_owned();
            if person.voice_embedding.is_some() {
                detail.push_str(", voice enrolled");
            }
            if cfg!(target_os = "macos") && self.metadata.pending.contains(&person.id) {
                detail.insert_str(0, "Sync pending · ");
            }
            let count = person.observations.len();
            if count == 1 {
                detail.push_str(", 1 observation");
            } else if count > 1 {
                detail.push_str(&format!(", {count} observations"));
            }
            if let Some(detail_name) = person_detail(person, &self.profiles) {
                detail = format!("{detail_name} · {detail}");
            }
            Item::new(key, person.display_name.as_str()).detail(detail)
        }));
        self.next_key = key;
        if let Some(id) = self
            .selected_key()
            .or_else(|| self.rows.items().first().map(|item| item.id))
        {
            cx.select(LIST, id);
        }
    }

    pub(super) fn cancel(&self) -> Option<Action> {
        if self.related.is_some() {
            Some(related::back())
        } else if self.profile.is_some() {
            Some(change(Edit::Back))
        } else {
            (!self.query.is_empty()).then(|| change(Edit::Clear))
        }
    }

    fn close_profile(&mut self, cx: &mut Context<Action>) {
        if self.profile.take().is_some() {
            if let Some(key) = self.selected_key() {
                cx.select(LIST, key);
            }
            cx.focus(LIST);
        }
    }

    pub(super) fn update(&mut self, edit: Edit, cx: &mut Context<Action>) {
        self.related = None;
        self.dismiss_receipt();
        match edit {
            Edit::Open(key) => {
                let Some(position) = self.rows.position(key) else {
                    return;
                };
                if self.selected_row == Some(position) && self.profile.is_some() {
                    self.close_profile(cx);
                    return;
                }
                self.selected_row = Some(position);
                self.profile = Some(profile_text(
                    &self.people[self.visible()[position]],
                    &self.profiles,
                    &self.metadata,
                ));
                cx.select(LIST, key);
                cx.focus(BACK);
                return;
            }
            Edit::Back => return self.close_profile(cx),
            Edit::Search(query) if query != self.query => self.query = query,
            Edit::Clear => {
                self.query.clear();
                cx.focus(SEARCH);
            }
            Edit::Filter(index) if index < FILTERS.len() && index != self.filter => {
                self.filter = index
            }
            Edit::Next(forward) => {
                let target = if forward {
                    self.page + 1
                } else {
                    self.page.saturating_sub(1)
                };
                if target == self.page || target >= people_page_count(self.matches.len()) {
                    return;
                }
                self.page = target;
                self.profile = None;
                self.selected_row = None;
                self.refresh_rows(cx);
                cx.focus(LIST);
                return;
            }
            _ => return,
        }
        self.selected_row = None;
        self.profile = None;
        self.page = 0;
        self.filter_people();
        self.refresh_rows(cx);
    }

    fn filters(&self, sidebar: bool) -> [View<Action>; 4] {
        let theme = appearance::theme();
        std::array::from_fn(|i| {
            let selected = i == self.filter;
            let count = (self.counts[i] > 0).then_some(self.counts[i]);
            let title = FILTERS[i].1;
            if sidebar && cfg!(target_os = "macos") {
                let icon = [
                    icons::USERS,
                    icons::EYE,
                    icons::IconName::EyeOff.path(),
                    icons::MIC,
                ][i];

                let accessible = format!(
                    "{}{}{}",
                    FILTERS[i].1,
                    count.map_or(String::new(), |n| format!(", {n}")),
                    if selected { ", selected" } else { "" }
                );
                return button(FILTERS[i].0, FILTERS[i].1, change(Edit::Filter(i)))
                    .focus_group("people-filters")
                    .control_style(ControlStyle {
                        text: theme.body,
                        leading: true,
                        accessibility_label: Some(accessible),
                        trailing_caption: count.map(|n| {
                            (
                                n.to_string(),
                                peel::TextStyle {
                                    size: 12,
                                    ..theme.secondary
                                },
                            )
                        }),
                        svg: Some(appearance::icon(icon, "").bytes),
                        svg_spacing: 8,
                        text_padding: Some((8, 0)),
                        ..Default::default()
                    })
                    .background(if selected {
                        theme.selection
                    } else {
                        theme.surface
                    })
                    .corner_radius(7)
                    .height(36);
            }
            let name = count.map_or_else(|| title.to_owned(), |n| format!("{title}  {n}"));
            button(FILTERS[i].0, &name, change(Edit::Filter(i)))
                .focus_group("people-filters")
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    accessibility_label: selected.then(|| format!("{name}, selected")),
                    text_padding: Some((10, 0)),
                    ..Default::default()
                })
                .background(if selected {
                    theme.selection
                } else {
                    theme.surface
                })
                .corner_radius(8)
                .height(34)
        })
    }

    pub(super) fn sidebar(&self) -> View<Action> {
        let mut parts = Vec::new();
        if !cfg!(target_os = "macos") {
            parts.push(heading("people-sidebar-title", "People").height(34));
        }
        parts.extend(self.filters(true));
        parts.push(spacer());
        column(parts)
            .gap(4)
            .padding(8)
            .background(appearance::theme().surface)
    }

    fn search(&self, native: bool) -> View<Action> {
        let mut search = input(SEARCH, copy::SEARCH_PLACEHOLDER, &self.query, |s| {
            change(Edit::Search(s))
        })
        .height(34);
        if native {
            search = search.control_style(appearance::field_style(false, None));
        }
        if !self.rows.items().is_empty() {
            search = search.navigates(LIST);
        }
        if let Some(cancel) = self.cancel() {
            search = search.on_cancel(cancel);
        }
        if self.query.is_empty() {
            search
        } else {
            row([
                search,
                button("people-clear", "Clear", change(Edit::Clear)).width(64),
            ])
            .height(34)
        }
    }

    fn directory(&self, width: f64, with_sidebar: bool, native: bool) -> View<Action> {
        let mut parts = Vec::new();
        if !with_sidebar {
            let [all, tracked, not_tracked, voice] = self.filters(false);
            let h = if native && width < 420. { 28 } else { 34 };
            parts.push(row([all, tracked]).height(h));
            parts.push(row([not_tracked, voice]).height(h));
        }
        if !native {
            parts.push(label("people-search-label", copy::SEARCH_LABEL).height(22));
            parts.push(self.search(false));
        }
        if self.rows.items().is_empty() {
            let empty = if self.people.is_empty() {
                copy::EMPTY
            } else {
                copy::SEARCH_EMPTY
            };
            parts.push(label("people-empty", empty).height(40));
            parts.push(spacer());
        } else {
            let mut list = list_box(LIST, "People", self.rows.clone(), |key| {
                change(Edit::Open(key))
            });
            if let Some(key) = self.selected_key() {
                list = list.initial_selection(key);
            }
            parts.push(list);
        }
        let pages = people_page_count(self.matches.len());
        if pages > 1 {
            let previous = button(
                "people-previous",
                copy::PREVIOUS_PAGE,
                change(Edit::Next(false)),
            )
            .enabled(self.page > 0);
            let status = label("people-page", copy::page_status(self.page, pages));
            let next = button("people-next", copy::NEXT_PAGE, change(Edit::Next(true)))
                .enabled(self.page + 1 < pages);
            if native && width < 420. {
                parts.push(
                    row([
                        button("people-previous", "Previous", change(Edit::Next(false)))
                            .accessibility(copy::PREVIOUS_PAGE)
                            .enabled(self.page > 0),
                        status.width(100),
                        button("people-next", "Next", change(Edit::Next(true)))
                            .accessibility(copy::NEXT_PAGE)
                            .enabled(self.page + 1 < pages),
                    ])
                    .height(30)
                    .gap(4)
                    .center_items(),
                );
            } else if width < 420. {
                parts.push(status.height(22));
                parts.push(row([previous, next]).height(34));
            } else {
                parts.push(
                    row([previous, status.width(100), next])
                        .height(34)
                        .center_items(),
                );
            }
        }
        column(parts).gap(if native && width < 420. { 4 } else { 8 })
    }

    pub(super) fn view(
        &self,
        width: f64,
        with_sidebar: bool,
        writable: bool,
        host: bool,
    ) -> View<Action> {
        let native = cfg!(target_os = "macos") && writable && self.related.is_none();
        let body = self.body(width, with_sidebar, writable, host, native);
        if !native {
            return body;
        }
        let mut parts = Vec::new();
        if width >= 720. || self.profile.is_none() {
            parts.push(self.controls(width));
        }
        parts.extend(self.status(width));
        parts.push(body);
        column(parts).gap(8)
    }

    fn body(
        &self,
        width: f64,
        with_sidebar: bool,
        writable: bool,
        host: bool,
        native: bool,
    ) -> View<Action> {
        let Some(profile) = &self.profile else {
            return self.directory(width, with_sidebar, native);
        };
        if let (Some(related), Some(person)) = (&self.related, self.selected_person()) {
            return related.view(&person.display_name);
        }
        let tools = writable.then(|| {
            row([
                button(
                    "people-contact",
                    "Edit details",
                    editor::command(editor::Command::ShowContact),
                ),
                button(
                    "people-timeline",
                    "Activity",
                    editor::command(editor::Command::ShowTimeline),
                ),
            ])
            .gap(8)
            .height(34)
        });
        let identity = self
            .selected_person()
            .filter(|person| writable && host && !self.metadata.pending.contains(&person.id))
            .and_then(|_| self.selected_key())
            .map(|key| {
                row([
                    button(
                        "people-identity",
                        "Edit identity",
                        editor::command(editor::Command::ShowIdentity(key, false)),
                    ),
                    button(
                        "people-merge",
                        "Merge duplicate",
                        editor::command(editor::Command::ShowIdentity(key, true)),
                    )
                    .enabled(
                        self.people
                            .iter()
                            .filter(|person| !self.metadata.pending.contains(&person.id))
                            .nth(1)
                            .is_some(),
                    ),
                ])
                .gap(8)
                .height(34)
            });
        let details = column(
            std::iter::once(
                row(
                    std::iter::once(button(BACK, copy::BACK_TO_PEOPLE, change(Edit::Back)))
                        .chain(self.selected_key().map(related::button_for)),
                )
                .gap(8)
                .height(34),
            )
            .chain(tools)
            .chain(identity)
            .chain(if native { self.retry(host) } else { None })
            .chain([document(PROFILE, "Person profile", profile.clone())]),
        )
        .gap(8);
        if width < 720. {
            details
        } else {
            row([
                self.directory(364., with_sidebar, native).width(364),
                details,
            ])
            .gap(16)
        }
    }
}

#[cfg(test)]
mod tests;
