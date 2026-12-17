use super::*;
use bruhs_models::{people_copy, profile_fields, EditorDraft, RelationshipProfile};
use bruhs_ui::tokens::APP_INPUT_TEXT_SIZE;
use peel::{editor, input, TextStyle};

#[cfg(test)]
mod tests;

pub(super) const FIRST: Key = "contact-company";
const ROLE: Key = "contact-role";
const EMAIL: Key = "contact-email";
const PHONE: Key = "contact-phone";
const LOCATION: Key = "contact-location";
const NOTES: Key = "contact-notes";

#[derive(Clone)]
pub(crate) enum Field {
    Company(String),
    Role(String),
    Email(String),
    Phone(String),
    Location(String),
    Notes(String),
    Focus(Key),
}

fn field(value: Field) -> Action {
    command(Command::Contact(value))
}

pub(super) struct Panel {
    person_id: String,
    before: Option<Arc<RelationshipProfile>>,
    editor_id: u64,
    draft: EditorDraft,
}

impl Panel {
    pub(super) fn new(
        person_id: String,
        before: Option<Arc<RelationshipProfile>>,
        editor_id: u64,
    ) -> Self {
        let fields = before
            .as_deref()
            .filter(|profile| profile.person_id == person_id)
            .map(profile_fields)
            .unwrap_or_default();
        Self {
            person_id,
            before,
            editor_id,
            draft: EditorDraft::new(fields),
        }
    }

    pub(super) fn update(&mut self, event: Field, cx: &mut Context<Action>) {
        let [company, role, email, phone, location, notes] = &mut self.draft.fields;
        match event {
            Field::Company(value) => *company = value,
            Field::Role(value) => *role = value,
            Field::Email(value) => *email = value,
            Field::Phone(value) => *phone = value,
            Field::Location(value) => *location = value,
            Field::Notes(value) => *notes = value,
            Field::Focus(key) => cx.focus(key),
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.draft.dirty()
    }

    pub(super) fn change(&self, now: i64) -> Result<Change, (Key, &'static str)> {
        let before = self.before.as_deref();
        if self.person_id.trim().is_empty()
            || before.is_some_and(|profile| profile.person_id != self.person_id)
        {
            return Err((FIRST, "Contact unavailable. Reopen the profile."));
        }
        let current = before.map(profile_fields).unwrap_or_default();
        let [company, role, email, phone, location, notes] = self
            .draft
            .details_to_save(current)
            .ok_or((FIRST, people_copy::DETAILS_CHANGED))?;
        Ok(Change::Relationship {
            before: self.before.clone(),
            next: Box::new(RelationshipProfile {
                person_id: self.person_id.clone(),
                company,
                role,
                email,
                phone,
                location,
                notes,
                items: before.map_or_else(Vec::new, |profile| profile.items.clone()),
                last_contacted_at_ms: before.and_then(|profile| profile.last_contacted_at_ms),
                updated_at_ms: now,
            }),
        })
    }

    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        let theme = appearance::theme();
        let columns = if width >= 624. {
            3
        } else if width < 420. && height >= 405. {
            1
        } else {
            2
        };
        let captions = height
            >= match columns {
                1 => 405.,
                2 => 284.,
                _ => 224.,
            };
        let line_height = if captions { 54 } else { 32 };
        let caption = |key, name: &'static str| {
            label(key, name).height(18).control_style(ControlStyle {
                text: appearance::small_label(),
                ..Default::default()
            })
        };
        let line = |key,
                    label_key,
                    name: &'static str,
                    value: &str,
                    change: fn(String) -> Action,
                    next| {
            let control = input(key, name, value, change)
                .height(32)
                .on_submit(field(Field::Focus(next)));
            if captions {
                column([caption(label_key, name), control])
                    .height(line_height)
                    .gap(4)
            } else {
                control
            }
        };
        let [company, role, email, phone, location, notes] = &self.draft.fields;
        let company = line(
            FIRST,
            "contact-company-label",
            "Company",
            company,
            |s| field(Field::Company(s)),
            ROLE,
        );
        let role = line(
            ROLE,
            "contact-role-label",
            "Role",
            role,
            |s| field(Field::Role(s)),
            EMAIL,
        );
        let email = line(
            EMAIL,
            "contact-email-label",
            "Email",
            email,
            |s| field(Field::Email(s)),
            PHONE,
        );
        let phone = line(
            PHONE,
            "contact-phone-label",
            "Phone",
            phone,
            |s| field(Field::Phone(s)),
            LOCATION,
        );
        let location = line(
            LOCATION,
            "contact-location-label",
            "Location",
            location,
            |s| field(Field::Location(s)),
            NOTES,
        );
        let mut parts = match columns {
            1 => vec![company, role, email, phone, location],
            2 => vec![
                row([company, role]).gap(8).height(line_height),
                row([email, phone]).gap(8).height(line_height),
                location,
            ],
            _ => vec![
                row([company, role, email]).gap(8).height(line_height),
                row([phone, location, spacer()]).gap(8).height(line_height),
            ],
        };
        if captions {
            parts.push(caption("contact-notes-label", "Notes"));
        }
        parts.push(
            editor(NOTES, "Notes", self.editor_id, notes, |s| {
                field(Field::Notes(s))
            })
            .control_style(ControlStyle {
                text: TextStyle {
                    size: APP_INPUT_TEXT_SIZE,
                    ..theme.body
                },
                text_padding: Some((8, 6)),
                fill: Some(theme.surface),
                ..appearance::outline(&theme, theme.surface)
            }),
        );
        column(parts).gap(if height >= 430. { 10 } else { 6 })
    }
}
