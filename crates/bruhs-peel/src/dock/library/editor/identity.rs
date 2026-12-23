use super::*;
use bruhs_models::{people_copy as copy, person_matches_query, review_alias};
use peel::{document, input, TextBuffer};

mod store;
#[cfg(test)]
mod tests;

const NAME: Key = "people-name";
const ALIAS: Key = "people-alias";
const SEARCH: Key = "people-merge-search";
const LIST: Key = "people-merge-list";
const CANCEL: Key = "knowledge-cancel";

#[derive(Clone)]
pub(crate) enum Field {
    Name(String),
    Alias(String),
    Remove(usize),
    Track,
    Query(String),
    Choose(u64),
    Back,
}

fn event(field: Field) -> Action {
    command(Command::Identity(field))
}

pub(super) struct Panel {
    source: Arc<PersonProfile>,
    host: Arc<dyn PeopleHost>,
    people: Vec<Arc<PersonProfile>>,
    profiles: Relationships,
    metadata: Arc<people::Metadata>,
    id: u64,
    generation: u64,
    name: String,
    alias: String,
    merging: bool,
    query: String,
    rows: Rows,
    matches: Vec<usize>,
    last_key: u64,
    review: Option<PersonChange>,
}

pub(super) struct Request {
    source: Arc<PersonProfile>,
    host: Arc<dyn PeopleHost>,
    profiles: Relationships,
    change: PersonChange,
}

impl Request {
    pub(super) fn destination(&self) -> &str {
        match &self.change {
            PersonChange::Merge(target) => &target.id,
            _ => &self.source.id,
        }
    }
}

impl Panel {
    pub(super) fn new(library: &Library, id: u64, key: u64, merging: bool) -> Option<Self> {
        let directory = &library.people;
        if !library.writable || directory.selected_key() != Some(key) {
            return None;
        }
        let source = directory.selected_person()?;
        if directory.metadata.pending.contains(&source.id) {
            return None;
        }
        let mut panel = Self {
            source: directory.people.iter().find(|p| p.id == source.id)?.clone(),
            host: library.people_host.clone()?,
            people: directory.people.clone(),
            profiles: directory.profiles.clone(),
            metadata: directory.metadata.clone(),
            id,
            generation: 0,
            name: source.display_name.clone(),
            alias: String::new(),
            merging,
            query: String::new(),
            rows: Rows::default(),
            matches: Vec::new(),
            last_key: id << 32,
            review: None,
        };
        if merging {
            panel.search();
        }
        Some(panel)
    }

    fn search(&mut self) {
        self.matches.clear();
        let mut items = Vec::new();
        for (i, person) in self.people.iter().enumerate() {
            if person.id == self.source.id
                || self.metadata.pending.contains(&person.id)
                || !person_matches_query(person, &self.query)
            {
                continue;
            }
            self.last_key += 1;
            self.matches.push(i);
            let detail = people::person_detail(person, &self.profiles).map_or_else(
                || person.id.clone(),
                |value| format!("{value} · {}", person.id),
            );
            items.push(Item::new(self.last_key, person.display_name.as_str()).detail(detail));
        }
        self.rows = people::contact_rows(items);
    }

    pub(super) fn first(&self) -> Key {
        if self.review.is_some() {
            CANCEL
        } else if self.merging {
            SEARCH
        } else if !self.alias.is_empty() {
            ALIAS
        } else {
            NAME
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.name != self.source.display_name || !self.alias.is_empty()
    }

    pub(super) fn update(&mut self, field: Field, cx: &mut Context<Action>) {
        if self.review.is_some() {
            if matches!(field, Field::Back) {
                self.review = None;
                cx.focus(self.first());
                self.generation += 1;
            }
            return;
        }
        match field {
            Field::Query(value) if self.merging => {
                self.query = value;
                self.search();
                if let Some(first) = self.rows.items().first() {
                    cx.select(LIST, first.id);
                }
            }
            Field::Choose(key) if self.merging => {
                let Some(index) = self.rows.position(key) else {
                    return;
                };
                self.review = Some(PersonChange::Merge(
                    self.people[self.matches[index]].clone(),
                ));
            }
            Field::Name(value) if !self.merging && self.alias.is_empty() => self.name = value,
            Field::Alias(value) if !self.merging && self.name == self.source.display_name => {
                self.alias = value
            }
            Field::Remove(i) if !self.merging && !self.dirty() && i < self.source.aliases.len() => {
                let mut aliases = self.source.aliases.clone();
                aliases.remove(i);
                self.review = Some(PersonChange::Aliases(aliases));
            }
            Field::Track if !self.merging && !self.dirty() => {
                self.review = Some(PersonChange::Track(!self.source.tracked))
            }
            _ => return,
        }
        self.generation += 1;
        if self.review.is_some() {
            cx.focus(CANCEL);
        }
    }

    fn change(&self) -> Result<Option<PersonChange>, String> {
        if let Some(review) = &self.review {
            return Ok(Some(review.clone()));
        }
        if self.name != self.source.display_name {
            let trimmed = self.name.trim();
            if trimmed.is_empty() {
                return Err(copy::RENAME_BLANK.into());
            }
            if trimmed == self.source.display_name {
                return Ok(None);
            }
            return Ok(Some(PersonChange::Rename(trimmed.into())));
        }
        if !self.alias.is_empty() {
            let alias = review_alias(
                self.people.iter().map(AsRef::as_ref),
                &self.source.id,
                &self.alias,
            )
            .map_err(|error| error.message())?;
            let mut names = self.source.aliases.clone();
            names.push(alias);
            return Ok(Some(PersonChange::Aliases(names)));
        }
        Ok(None)
    }

    pub(super) fn request(&self, generation: u64) -> Option<Request> {
        if self.generation != generation {
            return None;
        }
        Some(Request {
            source: self.source.clone(),
            host: self.host.clone(),
            profiles: self.profiles.clone(),
            change: self.change().ok()??,
        })
    }

    pub(super) fn confirm(&self) -> Option<View<Action>> {
        let change = self.change().ok().flatten()?;
        let caption = match change {
            PersonChange::Rename(_) => "Save name",
            PersonChange::Aliases(_) if self.review.is_some() => "Remove alias",
            PersonChange::Aliases(_) => copy::ALIAS_BUTTON,
            PersonChange::Track(true) => "Start tracking",
            PersonChange::Track(false) => "Stop tracking",
            PersonChange::Merge(_) => copy::MERGE_CONFIRM_BUTTON,
        };
        Some(
            button(
                "knowledge-save",
                caption,
                command(Command::SaveIdentity(self.id, self.generation)),
            )
            .background(appearance::theme().selection)
            .corner_radius(7),
        )
    }

    fn describe(&self, text: &mut TextBuffer, person: &PersonProfile) {
        text.push_styled(&person.display_name, appearance::theme().heading);
        text.push("\n");
        text.push(&person.id);
        if let Some(profile) = self.profiles.get(&person.id) {
            for value in [&profile.company, &profile.role, &profile.email] {
                if !value.trim().is_empty() {
                    text.push("\n");
                    text.push(value);
                }
            }
        }
        text.push(if person.tracked {
            "\nTracked"
        } else {
            "\nNot tracked"
        });
        text.push("\n\n");
    }

    fn review(&self, change: &PersonChange) -> (&'static str, View<Action>) {
        let mut text = TextBuffer::default();
        let title = match change {
            PersonChange::Merge(target) => {
                text.push("Duplicate to remove\n");
                self.describe(&mut text, &self.source);
                text.push("Profile to keep\n");
                self.describe(&mut text, target);
                text.push("Aliases, observations, reminders, private contact details and links move to the retained profile. Its voice sample takes priority. This action cannot be undone here.");
                if !target.tracked || !self.source.tracked {
                    text.push("\n\nTracking will remain off.");
                }
                "Review merge"
            }
            PersonChange::Track(enabled) => {
                self.describe(&mut text, &self.source);
                text.push(if *enabled{"Allow new meeting observations for this person when extraction is enabled?"}else{"Stop collecting new observations for this person? Existing observations will remain."});
                "Review tracking"
            }
            PersonChange::Aliases(aliases) => {
                self.describe(&mut text, &self.source);
                if let Some(alias) = self
                    .source
                    .aliases
                    .iter()
                    .find(|name| !aliases.contains(name))
                {
                    text.push(&format!("Remove “{alias}” from this profile?"));
                }
                "Review alias"
            }
            PersonChange::Rename(_) => unreachable!(),
        };
        (
            title,
            column([
                document("people-review", title, text.snapshot().start_at_top(true)),
                button(
                    "people-change-selection",
                    if self.merging {
                        "Choose another profile"
                    } else {
                        "Back to identity"
                    },
                    event(Field::Back),
                )
                .height(34),
            ])
            .gap(8),
        )
    }

    pub(super) fn view(&self) -> (&'static str, View<Action>) {
        if let Some(change) = &self.review {
            return self.review(change);
        }
        let source = &self.source;
        if self.merging {
            let mut search = input(
                SEARCH,
                copy::SEARCH_PLACEHOLDER,
                &self.query,
                move |value| event(Field::Query(value)),
            )
            .height(34);
            let choices = if self.matches.is_empty() {
                column([
                    label("people-no-duplicates", "No matching saved profiles.").height(26),
                    spacer(),
                ])
            } else {
                search = search.navigates(LIST);
                list_box(LIST, "Profiles to keep", self.rows.clone(), move |key| {
                    event(Field::Choose(key))
                })
            };
            return (
                "Merge duplicate",
                column([
                    label(
                        "people-source",
                        format!(
                            "Move {} ({}) into the profile you select.",
                            source.display_name, source.id
                        ),
                    )
                    .height(26),
                    heading("people-keep", "Choose the profile to keep").height(25),
                    search,
                    choices,
                ])
                .gap(8),
            );
        }
        let mut pieces = vec![
            label(
                "people-current-id",
                format!("{} · {}", source.display_name, source.id),
            )
            .height(23),
            heading("people-name-title", "Display name").height(24),
            input(NAME, "Display name", &self.name, move |v| {
                event(Field::Name(v))
            })
            .enabled(self.alias.is_empty())
            .height(34),
            heading("people-alias-title", copy::ALIASES_HEADING).height(24),
            input(ALIAS, copy::ALIAS_PLACEHOLDER, &self.alias, move |v| {
                event(Field::Alias(v))
            })
            .enabled(self.name == source.display_name)
            .height(34),
        ];
        if let Err(reason) = self.change() {
            pieces.push(label("people-problem", reason).height(40));
        }
        if source.aliases.is_empty() || self.dirty() {
            pieces.push(
                label(
                    "people-alias-status",
                    if self.dirty() {
                        "Save or clear this edit before changing another field."
                    } else {
                        copy::ALIASES_EMPTY
                    },
                )
                .height(24),
            );
            pieces.push(spacer());
        } else {
            let rows =
                Rows::new(
                    source.aliases.iter().enumerate().map(|(i, value)| {
                        Item::new(i as u64 + 1, value.as_str()).trailing("Remove…")
                    }),
                )
                .expect("distinct alias positions");
            pieces.push(list_box(
                "people-aliases",
                "Choose an alias to remove",
                rows,
                move |key| {
                    event(Field::Remove(
                        usize::try_from(key)
                            .ok()
                            .and_then(|key| key.checked_sub(1))
                            .unwrap_or(usize::MAX),
                    ))
                },
            ));
        }
        pieces.push(
            row([
                label(
                    "people-tracking",
                    if source.tracked {
                        "Observations tracked"
                    } else {
                        "Observations off"
                    },
                ),
                button(
                    "people-track",
                    if source.tracked {
                        "Stop tracking…"
                    } else {
                        "Start tracking…"
                    },
                    event(Field::Track),
                )
                .enabled(!self.dirty()),
            ])
            .center_items()
            .gap(8)
            .height(34),
        );
        ("Edit identity", column(pieces).gap(8))
    }
}
