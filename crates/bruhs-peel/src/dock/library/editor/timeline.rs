use super::*;
use bruhs_models::{
    people_copy, RelationshipDue, RelationshipItem, RelationshipItemEdit, RelationshipItemKind,
    RelationshipProfile, RELATIONSHIP_ITEM_KINDS,
};
use peel::editor;
use std::collections::HashSet;

#[cfg(test)]
mod tests;

pub(super) const FIRST: Key = "timeline-text";
const LIST: Key = "timeline-list";
const ADD: Key = "timeline-add";
const APPLY: Key = "timeline-apply";
const DUE: Key = "timeline-due";
const TOGGLE: Key = "timeline-toggle";
const DELETE: Key = "timeline-delete";
const CANCEL_EDIT: Key = "timeline-cancel-edit";
const INVALID: &str = "This timeline has changed. Reopen the contact.";

#[derive(Clone)]
pub(crate) enum Field {
    Text(String),
    Kind(RelationshipItemKind),
    Due,
    Submit,
    Open(u64),
    Check(u64, bool),
    Delete,
    Cancel,
}

fn field(value: Field) -> Action {
    command(Command::Timeline(value))
}

struct Editing {
    index: usize,
    previous_completion: Option<i64>,
    draft: RelationshipItemEdit,
}

pub(super) struct Panel {
    before: Option<Arc<RelationshipProfile>>,
    staged: RelationshipProfile,
    valid: bool,
    changed: bool,
    editor_id: u64,
    new_id: String,
    draft: RelationshipItemEdit,
    editing: Option<Editing>,
    keys: Vec<u64>,
    next_key: u64,
    rows: Rows,
}

impl Panel {
    pub(super) fn new(
        person_id: String,
        before: Option<Arc<RelationshipProfile>>,
        editor_id: u64,
    ) -> Self {
        let staged = before
            .as_deref()
            .cloned()
            .unwrap_or_else(|| RelationshipProfile::new(&person_id, 0));
        let mut seen = HashSet::new();
        let valid = !person_id.trim().is_empty()
            && staged.person_id == person_id
            && staged
                .items
                .iter()
                .all(|item| !item.id.trim().is_empty() && seen.insert(item.id.as_str()));
        let count = u64::try_from(staged.items.len()).expect("item count fits row keys");
        let mut panel = Self {
            before,
            staged,
            valid,
            changed: false,
            editor_id,
            new_id: bruhs_models::Uuid::new_v4().to_string(),
            draft: RelationshipItemEdit {
                kind: RelationshipItemKind::Interaction,
                text: String::new(),
                due: RelationshipDue::None,
            },
            editing: None,
            keys: (1..=count).collect(),
            next_key: count + 1,
            rows: Rows::default(),
        };
        panel.refresh();
        panel
    }

    fn refresh(&mut self) {
        self.changed = self.before.as_ref().map_or_else(
            || !self.staged.items.is_empty(),
            |old| old.items != self.staged.items,
        );
        self.rows = Rows::new(
            self.keys
                .iter()
                .zip(&self.staged.items)
                .map(|(&key, item)| {
                    let complete = item.completed_at_ms.is_some();
                    let action = if complete { "Reopen" } else { "Complete" };
                    let mut detail = item.kind.label().to_owned();
                    if item.due_at_ms.is_some() {
                        detail.push_str(", due");
                    }
                    if complete {
                        detail.push_str(", completed");
                    }
                    Item::new(key, item.text.as_str())
                        .detail(detail)
                        .checked(complete)
                        .check_label(format!("{action} {}", item.text))
                }),
        )
        .expect("distinct timeline rows");
    }

    pub(super) fn dirty(&self) -> bool {
        self.valid
            && (self.changed
                || !self.draft.text.trim().is_empty()
                || self.editing.as_ref().is_some_and(|edit| {
                    let old = &self.staged.items[edit.index];
                    let draft = &edit.draft;
                    draft.text.trim() != old.text
                        || old.kind != draft.kind
                        || old.due_at_ms != draft.due.resolve(draft.kind, old.due_at_ms, 0)
                }))
    }

    pub(super) fn change(&self, now: i64) -> Result<Change, (Key, &'static str)> {
        if !self.valid {
            return Err((FIRST, INVALID));
        }
        if !self.dirty() {
            return Err((FIRST, people_copy::ITEM_BLANK));
        }
        let mut next = self.staged.clone();
        if let Some(edit) = &self.editing {
            if edit.draft.text.trim().is_empty() {
                return Err((FIRST, people_copy::ITEM_BLANK));
            }
            next.edit_item(&self.staged.items[edit.index].id, edit.draft.clone(), now);
        }
        if !self.draft.text.trim().is_empty() {
            next.add_item(self.new_item(now), now);
        }
        next.updated_at_ms = now;
        Ok(Change::Relationship {
            before: self.before.clone(),
            next: Box::new(next),
        })
    }

    fn new_item(&self, now: i64) -> RelationshipItem {
        let mut item =
            RelationshipItem::with_due(self.draft.kind, &self.draft.text, self.draft.due, now);
        item.id.clone_from(&self.new_id);
        item
    }

    fn finish(&mut self, cx: &mut Context<Action>) {
        self.editor_id = self.editor_id.wrapping_add(1 << 32);
        if let Some(edit) = self.editing.take() {
            if let Some(&row) = self
                .keys
                .get(edit.index.min(self.keys.len().saturating_sub(1)))
            {
                cx.select(LIST, row);
                cx.focus(LIST);
                return;
            }
        }
        cx.focus(FIRST);
    }

    pub(super) fn update(&mut self, field: Field, cx: &mut Context<Action>) {
        if !self.valid {
            return;
        }
        let draft = self
            .editing
            .as_mut()
            .map_or(&mut self.draft, |edit| &mut edit.draft);
        match field {
            Field::Text(text) => draft.text = text,
            Field::Kind(kind) => draft.kind = kind,
            Field::Due if RelationshipDue::applies_to(draft.kind) => {
                draft.due = match draft.due {
                    RelationshipDue::Tomorrow => RelationshipDue::None,
                    RelationshipDue::None => RelationshipDue::Tomorrow,
                };
            }
            Field::Submit => {
                if draft.text.trim().is_empty() {
                    cx.focus(FIRST);
                    return;
                }
                let now = EpochMs::now().as_millis();
                if let Some(edit) = &self.editing {
                    let id = self.staged.items[edit.index].id.clone();
                    self.staged.edit_item(&id, edit.draft.clone(), now);
                } else {
                    let item = self.new_item(now);
                    self.staged.add_item(item, now);
                    self.new_id = bruhs_models::Uuid::new_v4().to_string();
                    self.keys.insert(0, self.next_key);
                    cx.select(LIST, self.next_key);
                    self.next_key += 1;
                    self.draft.text.clear();
                    self.draft.due = RelationshipDue::None;
                }
                self.refresh();
                self.finish(cx);
            }
            Field::Open(key) if self.editing.is_none() => {
                let Some(index) = self.rows.position(key) else {
                    return;
                };
                let item = &self.staged.items[index];
                self.editing = Some(Editing {
                    index,
                    previous_completion: item.completed_at_ms,
                    draft: RelationshipItemEdit {
                        kind: item.kind,
                        text: item.text.clone(),
                        due: if item.due_at_ms.is_some() {
                            RelationshipDue::Tomorrow
                        } else {
                            RelationshipDue::None
                        },
                    },
                });
                self.editor_id = self.editor_id.wrapping_add(1 << 32);
                cx.focus(FIRST);
            }
            Field::Check(key, done) => {
                let Some(index) = self.rows.position(key) else {
                    return;
                };
                let item = &self.staged.items[index];
                if item.completed_at_ms.is_some() == done {
                    return;
                }
                let id = item.id.clone();
                self.staged.toggle_item(&id, EpochMs::now().as_millis());
                if done {
                    if let Some(previous) = self
                        .before
                        .as_ref()
                        .and_then(|old| old.items.iter().find(|item| item.id == id))
                        .and_then(|item| item.completed_at_ms)
                    {
                        self.staged.items[index].completed_at_ms = Some(previous);
                    }
                }
                self.refresh();
            }
            Field::Delete => {
                let Some(edit) = &self.editing else {
                    return;
                };
                let id = self.staged.items[edit.index].id.clone();
                self.staged.remove_item(&id, EpochMs::now().as_millis());
                self.keys.remove(edit.index);
                self.refresh();
                self.finish(cx);
            }
            Field::Cancel => {
                if let Some(edit) = &self.editing {
                    self.staged.items[edit.index].completed_at_ms = edit.previous_completion;
                    self.refresh();
                    self.finish(cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        if !self.valid {
            return label(FIRST, INVALID);
        }
        let draft = self
            .editing
            .as_ref()
            .map_or(&self.draft, |edit| &edit.draft);
        let compact = height < 270.;
        let gap = if compact { 3 } else { 8 };
        let theme = appearance::theme();
        let keys = [
            "timeline-interaction",
            "timeline-commitment",
            "timeline-reminder",
            "timeline-note",
        ];
        let mut kinds = keys
            .into_iter()
            .zip(RELATIONSHIP_ITEM_KINDS)
            .map(|(key, kind)| choice(key, kind.label(), Field::Kind(kind), draft.kind == kind));
        let mut body = Vec::new();
        if width < 460. {
            body.push(row(kinds.by_ref().take(2)).gap(gap).height(28));
        }
        body.push(row(kinds).gap(gap).height(28));
        let editing = self.editing.is_some();
        let title = if editing {
            "Item text"
        } else {
            "New relationship item"
        };
        if !compact {
            body.push(
                label("timeline-label", title)
                    .height(18)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    }),
            );
        }
        body.push(
            editor(FIRST, title, self.editor_id, &draft.text, |text| {
                field(Field::Text(text))
            })
            .on_submit(field(Field::Submit))
            .control_style(ControlStyle {
                text_padding: Some((8, 5)),
                ..appearance::outline(&theme, theme.surface)
            })
            .height(if compact { 32 } else { 48 }),
        );
        let mut controls = Vec::new();
        if RelationshipDue::applies_to(draft.kind) {
            let due = if self
                .editing
                .as_ref()
                .is_some_and(|edit| self.staged.items[edit.index].due_at_ms.is_some())
            {
                "Keep due date"
            } else {
                people_copy::DUE_TOMORROW
            };
            controls.push(choice(
                DUE,
                due,
                Field::Due,
                draft.due == RelationshipDue::Tomorrow,
            ));
        } else {
            controls.push(spacer());
        }
        let (key, action) = if editing {
            (APPLY, "Apply")
        } else {
            (ADD, "Add")
        };
        controls.push(
            button(key, action, field(Field::Submit))
                .enabled(!draft.text.trim().is_empty())
                .width(78),
        );
        body.push(row(controls).height(30).gap(gap));
        if let Some(edit) = &self.editing {
            let done = self.staged.items[edit.index].completed_at_ms.is_some();
            body.push(
                row([
                    button(
                        TOGGLE,
                        if done { "Reopen" } else { "Complete" },
                        field(Field::Check(self.keys[edit.index], !done)),
                    ),
                    button(DELETE, "Delete", field(Field::Delete)),
                    button(CANCEL_EDIT, "Cancel edit", field(Field::Cancel)),
                ])
                .height(30)
                .gap(gap),
            );
            if self.draft.text.trim().is_empty() {
                body.push(spacer());
            } else {
                body.push(
                    label("timeline-pending", "Save also adds your new item")
                        .fill_height()
                        .control_style(ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        }),
                );
            }
        } else if self.staged.items.is_empty() {
            body.push(label("timeline-empty", "No items yet").fill_height());
        } else {
            body.push(
                list_box(LIST, "Relationship items", self.rows.clone(), |id| {
                    field(Field::Open(id))
                })
                .on_check(|id, done| field(Field::Check(id, done))),
            );
        }
        column(body).gap(gap)
    }
}

fn choice(key: Key, title: &'static str, action: Field, selected: bool) -> View<Action> {
    if selected {
        button(key, format!("✓ {title}"), field(action))
            .toggled(true)
            .background(appearance::theme().selection)
            .corner_radius(7)
    } else {
        button(key, title, field(action)).toggled(false)
    }
}
