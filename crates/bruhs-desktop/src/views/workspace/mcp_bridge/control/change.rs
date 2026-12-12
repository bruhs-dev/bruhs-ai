//! A reviewed delta owns both versions. Recheck the exact live record at
//! approval and again before undo, even when an ID was deleted and reused.
use super::*;
use bruhs_models::{
    FinanceTransaction, MeetingNote, RelationshipItemKind, WorkflowOperation as Op, WorkoutLog,
};

const STALE: &str =
    "The record changed, disappeared or is ambiguous. Refresh and submit a new review.";
fn unique<T>(records: &[T], matches: impl Fn(&T) -> bool) -> Result<usize, &'static str> {
    let mut hits = records.iter().enumerate().filter(|(_, v)| matches(v));
    let (i, _) = hits.next().ok_or(STALE)?;
    if hits.next().is_some() {
        return Err(STALE);
    }
    Ok(i)
}

pub(super) struct Edit<T> {
    index: usize,
    original: T,
    revised: Option<T>,
}
impl<T: PartialEq + Clone> Edit<T> {
    fn prepare(
        items: &[T],
        matches: impl Fn(&T) -> bool,
        delete: bool,
        update: impl FnOnce(&mut T) -> Result<(), &'static str>,
    ) -> Result<Self, &'static str> {
        let index = unique(items, matches)?;
        let original = items[index].clone();
        let revised = if delete {
            None
        } else {
            let mut next = original.clone();
            update(&mut next)?;
            if next == original {
                return Err("The requested change is already applied.");
            }
            Some(next)
        };
        Ok(Self {
            index,
            original,
            revised,
        })
    }

    fn apply(
        &self,
        items: &mut Vec<T>,
        undo: bool,
        same: impl Fn(&T, &T) -> bool,
    ) -> Result<(), &'static str> {
        let target = |v: &T| same(v, &self.original);
        if undo && self.revised.is_none() {
            if items.iter().any(target) {
                return Err(STALE);
            }
            items.insert(self.index.min(items.len()), self.original.clone());
            return Ok(());
        }
        let i = unique(items, target)?;
        let (expected, next) = if undo {
            (self.revised.as_ref().ok_or(STALE)?, Some(&self.original))
        } else {
            (&self.original, self.revised.as_ref())
        };
        if items.get(i) != Some(expected) {
            return Err(STALE);
        }
        if let Some(value) = next {
            items[i] = value.clone();
        } else {
            items.remove(i);
        }
        Ok(())
    }
}

pub(super) enum Change {
    Task(Box<Edit<DesktopWorkItem>>, Option<DesktopWorkItem>),
    Calendar(Edit<DesktopCalendarEvent>),
    Knowledge(Edit<KnowledgeDocument>),
    Capture(Edit<CaptureRecord>),
    Note(Edit<MeetingNote>, Vec<bruhs_models::MeetingFolder>),
    Draft(Edit<InboxConversation>),
    Workout(Edit<WorkoutLog>),
    Transaction(Edit<std::sync::Arc<FinanceTransaction>>),
    Reminder(Edit<RelationshipProfile>, String, String),
    Notifications(bool, bool),
    Chat {
        id: String,
        title: String,
        shelf: ShelfSnapshot,
        unread: bool,
        new_title: String,
        revised: ShelfSnapshot,
    },
}

impl Change {
    pub(super) fn prepare(
        w: &Workspace,
        action: &DesktopAction,
        cx: &App,
    ) -> Result<Option<Self>, &'static str> {
        use DesktopAction::*;
        let (domain, id, replacement, completion, delete) = match action {
            UpdateRecord {
                target_id,
                replacement,
            } => (
                replacement.domain(),
                target_id,
                Some(replacement),
                None,
                false,
            ),
            DeleteRecord { domain, target_id } => (*domain, target_id, None, None, true),
            Complete {
                domain,
                target_id,
                completed,
            } => (*domain, target_id, None, Some(*completed), false),
            SetNotifications { in_app } => {
                return Ok(Some(Self::Notifications(
                    w.thread_notifications.in_app,
                    *in_app,
                )))
            }
            _ => return Ok(None),
        };
        let now = EpochMs::now();
        let ms = now.as_millis();
        if delete
            && domain == AgentDomain::Knowledge
            && w.knowledge_documents
                .iter()
                .any(|v| v.id == *id && !v.attachments.is_empty())
        {
            return Err("Use Knowledge to delete documents with attachments.");
        }
        let change = match domain {
            AgentDomain::Tasks => {
                let edit = Edit::prepare(
                    &w.work_items,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        if let Some(done) = completion {
                            if (v.status == DesktopWorkItemStatus::Done) == done {
                                return Err("Task already has the requested completion state.");
                            }
                            v.status = if done {
                                DesktopWorkItemStatus::Done
                            } else {
                                DesktopWorkItemStatus::Todo
                            };
                        } else if let Some(Op::CreateTask { title }) = replacement {
                            v.title.clone_from(title);
                        }
                        v.updated_at = now;
                        Ok(())
                    },
                )?;
                let successor = if completion == Some(true) {
                    tasks_ui::next_recurring_desktop_item(&edit.original)
                } else {
                    None
                };
                Self::Task(Box::new(edit), successor)
            }
            AgentDomain::Calendar => {
                let edit = Edit::prepare(
                    &w.calendar_events,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        let Some(Op::CreateCalendarEvent {
                            title,
                            start_at_ms,
                            end_at_ms,
                        }) = replacement
                        else {
                            return Err(STALE);
                        };
                        let start = EpochMs::saturating_from_f64(*start_at_ms).as_millis();
                        let end = EpochMs::saturating_from_f64(*end_at_ms).as_millis();
                        let local = |t| {
                            bruhs_time::Timestamp::from_millis(t)
                                .map(|t| t.to_local().datetime())
                                .ok_or("Invalid event instant.")
                        };
                        if v.all_day {
                            return Err("Use Calendar to edit all-day events.");
                        }
                        v.title.clone_from(title);
                        v.start_at = local(start)?;
                        v.end_at = local(end)?;
                        v.loaded_instants = Some((start, end));
                        Ok(())
                    },
                )?;
                if edit.original.provider.is_some() {
                    return Err("Provider events are read-only.");
                }
                Self::Calendar(edit)
            }
            AgentDomain::Capture => {
                let edit = Edit::prepare(
                    &w.captures,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        let Some(Op::AddCapture { content }) = replacement else {
                            return Err(STALE);
                        };
                        let record = CaptureRecord::new(v.kind, content, ms)
                            .map_err(|_| "Invalid capture.")?;
                        v.title = record.title;
                        v.body = record.body;
                        v.updated_at_ms = ms;
                        Ok(())
                    },
                )?;
                if edit.original.target_id.is_some() {
                    return Err("Open the linked record to change this capture.");
                }
                Self::Capture(edit)
            }
            AgentDomain::Knowledge => Self::Knowledge(Edit::prepare(
                &w.knowledge_documents,
                |v| v.id == *id,
                delete,
                |v| {
                    let Some(Op::CreateKnowledgeNote { title, body }) = replacement else {
                        return Err(STALE);
                    };
                    v.revise(title, body, v.tags.clone(), ms);
                    Ok(())
                },
            )?),
            AgentDomain::Meetings => Self::Note(
                Edit::prepare(
                    &w.meeting_notes,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        let Some(Op::CreateMeetingNote { title, body }) = replacement else {
                            return Err(STALE);
                        };
                        if !MeetingNote::valid_content(title, body) {
                            return Err("Invalid meeting note.");
                        }
                        v.title.clone_from(title);
                        v.body.clone_from(body);
                        v.updated_at = ms.max(v.created_at);
                        Ok(())
                    },
                )?,
                if delete {
                    w.meeting_folders.clone()
                } else {
                    Vec::new()
                },
            ),
            AgentDomain::Inbox => {
                let edit = Edit::prepare(
                    &w.inbox_conversations,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        let Some(Op::DraftInboxMessage { recipient, body }) = replacement else {
                            return Err(STALE);
                        };
                        if v.participants.len() != 1 || v.participants[0].display_name != *recipient
                        {
                            return Err("Draft recipient changed.");
                        }
                        v.upsert_draft(body, ms);
                        Ok(())
                    },
                )?;
                let v = &edit.original;
                if v.external_id.is_some() || v.messages.len() != 1 || v.draft_body().is_empty() {
                    return Err("Only standalone local drafts can be changed.");
                }
                Self::Draft(edit)
            }
            AgentDomain::Finance => {
                let edit = Edit::prepare(
                    &w.life_context.finance.transactions,
                    |v| v.id == *id,
                    delete,
                    |v| {
                        let Some(Op::AddFinanceTransaction {
                            merchant,
                            category,
                            amount_minor,
                        }) = replacement
                        else {
                            return Err(STALE);
                        };
                        let v = std::sync::Arc::make_mut(v);
                        v.merchant.clone_from(merchant);
                        v.category.clone_from(category);
                        v.amount_minor = *amount_minor;
                        Ok(())
                    },
                )?;
                if edit.original.account_id.is_some() || edit.original.currency != "USD" {
                    return Err("Only manual USD entries can be changed.");
                }
                Self::Transaction(edit)
            }
            AgentDomain::Health => Self::Workout(Edit::prepare(
                &w.life_context.health.workouts,
                |v| v.id == *id,
                delete,
                |v| {
                    let Some(Op::LogWorkout { activity, minutes }) = replacement else {
                        return Err(STALE);
                    };
                    v.activity.clone_from(activity);
                    v.duration_minutes = *minutes;
                    Ok(())
                },
            )?),
            AgentDomain::People => {
                let index = unique(&w.relationships, |p| p.items.iter().any(|i| i.id == *id))?;
                let owner = &w.relationships[index].person_id;
                let people = &w.meetings_hub.read(cx).people;
                let person_index = unique(people, |p| p.id == *owner)?;
                Self::Reminder(
                    Edit::prepare(
                        &w.relationships,
                        |p| p.person_id == *owner,
                        false,
                        |profile| {
                            let index = unique(&profile.items, |item| item.id == *id)?;
                            let item = &mut profile.items[index];
                            if item.kind != RelationshipItemKind::Reminder {
                                return Err("Only reminders can be changed.");
                            }
                            if delete {
                                profile.items.remove(index);
                            } else if let Some(done) = completion {
                                item.completed_at_ms = done.then_some(ms);
                            } else if let Some(Op::CreatePersonReminder {
                                person_id,
                                person,
                                reminder,
                            }) = replacement
                            {
                                if person_id != owner
                                    || *person != people[person_index].display_name
                                {
                                    return Err(STALE);
                                }
                                item.text.clone_from(reminder);
                            }
                            profile.updated_at_ms = ms;
                            Ok(())
                        },
                    )?,
                    id.clone(),
                    people[person_index].display_name.clone(),
                )
            }
            AgentDomain::Chat => {
                let t = &w.threads[unique(&w.threads, |t| t.id == *id)?];
                let title = t.chat.read(cx).thread_title.clone();
                let new_title = if let Some(Op::CreateChatThread { title }) = replacement {
                    title.clone()
                } else {
                    title.clone()
                };
                let shelf = w.shelf_snapshot(id).ok_or(STALE)?;
                let mut revised = shelf.clone();
                if let Some(done) = completion {
                    revised.settled = done;
                    revised.settled_at_ms = done.then_some(now);
                    revised.idle_settle_resumed_at = (!done).then_some(t.updated_at_ms);
                    revised.active_rank = None;
                    if done {
                        revised.pinned = false;
                        revised.pin_rank = None;
                        revised.snoozed_until_ms = None;
                    }
                }
                Self::Chat {
                    id: id.clone(),
                    title,
                    shelf,
                    unread: w.unread_thread_ids.contains(id),
                    new_title,
                    revised,
                }
            }
        };
        Ok(Some(change))
    }

    pub(super) fn label(&self) -> &str {
        match self {
            Self::Task(e, _) => &e.original.title,
            Self::Calendar(e) => &e.original.title,
            Self::Knowledge(e) => &e.original.title,
            Self::Capture(e) => &e.original.title,
            Self::Note(e, _) => &e.original.title,
            Self::Draft(e) => &e.original.subject,
            Self::Workout(e) => &e.original.activity,
            Self::Transaction(e) => &e.original.merchant,
            Self::Reminder(e, id, name) => e
                .original
                .items
                .iter()
                .find(|i| i.id == *id)
                .map_or(name.as_str(), |i| i.text.as_str()),
            Self::Notifications(..) => "In-app thread alerts",
            Self::Chat { title, .. } => title,
        }
    }

    pub(super) fn apply(
        &self,
        w: &mut Workspace,
        undo: bool,
        cx: &mut Context<'_, Workspace>,
    ) -> Result<(), &'static str> {
        match self {
            Self::Task(edit, successor) => {
                if let Some(next) = successor {
                    if undo {
                        let i = unique(&w.work_items, |v| v.id == next.id)?;
                        if w.work_items[i] != *next {
                            return Err(STALE);
                        }
                    } else if w.work_items.iter().any(|v| v.id == next.id) {
                        return Err(STALE);
                    }
                }
                edit.apply(&mut w.work_items, undo, |a, b| a.id == b.id)?;
                if let Some(next) = successor {
                    if undo {
                        w.work_items.retain(|v| v.id != next.id);
                    } else {
                        w.work_items.insert(0, next.clone());
                    }
                }
                if w.selected_work_item_id
                    .as_ref()
                    .is_some_and(|id| !w.work_items.iter().any(|v| &v.id == id))
                {
                    w.selected_work_item_id = None;
                    w.task_detail_menu_open = None;
                }
            }
            Self::Calendar(e) => {
                e.apply(&mut w.calendar_events, undo, |a, b| a.id == b.id)?;
                if !undo
                    && e.revised.is_none()
                    && w.selected_calendar_event_id.as_ref() == Some(&e.original.id)
                {
                    w.selected_calendar_event_id = None;
                }
            }
            Self::Knowledge(e) => e.apply(&mut w.knowledge_documents, undo, |a, b| a.id == b.id)?,
            Self::Capture(e) => e.apply(&mut w.captures, undo, |a, b| a.id == b.id)?,
            Self::Note(e, folders) => {
                if e.revised.is_none() {
                    let mut after = folders.clone();
                    bruhs_models::forget_folder_item(
                        &mut after,
                        &bruhs_models::MeetingFolderItem::Note(e.original.id.clone()),
                    );
                    if &w.meeting_folders != if undo { &after } else { folders } {
                        return Err(STALE);
                    }
                    e.apply(&mut w.meeting_notes, undo, |a, b| a.id == b.id)?;
                    w.meeting_folders = if undo { folders.clone() } else { after };
                } else {
                    e.apply(&mut w.meeting_notes, undo, |a, b| a.id == b.id)?;
                }
            }
            Self::Draft(e) => e.apply(&mut w.inbox_conversations, undo, |a, b| a.id == b.id)?,
            Self::Workout(e) => e.apply(&mut w.life_context.health.workouts, undo, |a, b| {
                a.id == b.id
            })?,
            Self::Transaction(e) => {
                e.apply(&mut w.life_context.finance.transactions, undo, |a, b| {
                    a.id == b.id
                })?
            }
            Self::Reminder(e, id, name) => {
                let people = &w.meetings_hub.read(cx).people;
                if people[unique(people, |p| p.id == e.original.person_id)?].display_name != *name
                    || w.relationships.iter().any(|p| {
                        p.person_id != e.original.person_id && p.items.iter().any(|i| i.id == *id)
                    })
                {
                    return Err(STALE);
                }
                e.apply(&mut w.relationships, undo, |a, b| {
                    a.person_id == b.person_id
                })?;
            }
            Self::Notifications(old, new) => {
                if w.thread_notifications.in_app != if undo { *new } else { *old } {
                    return Err(STALE);
                }
                w.thread_notifications.in_app = if undo { *old } else { *new };
            }
            Self::Chat {
                id,
                title,
                shelf,
                unread,
                new_title,
                revised,
            } => {
                let revised_unread = *unread && !(shelf != revised && revised.settled);
                let original = (title, shelf, *unread);
                let changed = (new_title, revised, revised_unread);
                let (before, after) = if undo {
                    (changed, original)
                } else {
                    (original, changed)
                };
                let i = unique(&w.threads, |t| t.id == *id)?;
                let chat = &w.threads[i].chat;
                let view = chat.read(cx);
                if view.is_working()
                    || view.thread_title != *before.0
                    || w.shelf_snapshot(id).as_ref() != Some(before.1)
                    || w.unread_thread_ids.contains(id) != before.2
                {
                    return Err(STALE);
                }
                if before.0 != after.0 {
                    chat.update(cx, |v, cx| {
                        v.thread_title.clone_from(after.0);
                        cx.notify();
                    });
                }
                after.1.restore(&mut w.threads[i]);
                if after.2 {
                    w.unread_thread_ids.insert(id.clone());
                } else {
                    w.unread_thread_ids.remove(id);
                }
            }
        }
        Ok(())
    }
}
