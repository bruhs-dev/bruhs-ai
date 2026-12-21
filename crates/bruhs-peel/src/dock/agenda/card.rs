use super::*;

#[cfg(all(test, target_os = "macos"))]
mod tests;
mod view;
pub(super) use view::color;

const LINK: &str = "calendar-event-provider";

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Details,
    Task,
    Delete,
    Visit,
    Opened(bool),
}

pub(super) struct Preview {
    pub(super) origin: Key,
    anchor: Option<Rect>,
    binding: peel::ButtonBinding,
    event: Appointment,
    provider: bool,
    raw: Option<CalendarEvent>,
    task: Option<String>,
    active: bool,
    opening: bool,
}

fn unique<T>(mut found: impl Iterator<Item = T>) -> Option<T> {
    let value = found.next()?;
    found.next().is_none().then_some(value)
}

fn provider_event<'a>(a: &'a Agenda, id: &str) -> Option<&'a CalendarEvent> {
    unique(a.google_events.iter().filter(|e| e.id == id))
}

fn source_task<'a>(items: &'a [Arc<Task>], id: &str) -> Option<(usize, &'a str)> {
    if id.trim().is_empty() {
        return None;
    }
    let (index, task) = unique(
        items
            .iter()
            .enumerate()
            .filter(|(_, t)| t.planning.has_time_block(id)),
    )?;
    if task.id.trim().is_empty() || items.iter().filter(|t| t.id == task.id).nth(1).is_some() {
        return None;
    }
    Some((index, &task.id))
}

impl Preview {
    pub(super) fn primary(&self) -> Key {
        if self.provider {
            "calendar-card-details"
        } else {
            "calendar-card-edit"
        }
    }

    fn provider_link(&self) -> Option<&str> {
        let link = self.raw.as_ref()?.html_link.as_deref()?.trim();
        crate::panel::valid_preview_url(link).then_some(link)
    }

    pub(super) fn current(&self, a: &Agenda) -> bool {
        let expected = &self.event;
        let events = if self.provider {
            if provider_event(a, &expected.id) != self.raw.as_ref() {
                return false;
            }
            a.provider.as_slice()
        } else {
            a.events.as_slice()
        };
        !expected.id.trim().is_empty()
            && unique(events.iter().filter(|e| e.id == expected.id)).is_some_and(|e| {
                expected.title == e.title
                    && expected.color == e.color
                    && expected.notes == e.notes
                    && expected.all_day == e.all_day
                    && expected.start_at == e.start_at
                    && expected.end_at == e.end_at
                    && expected.start_at_ms == e.start_at_ms
                    && expected.end_at_ms == e.end_at_ms
            })
    }
}

impl EventForm {
    pub(super) fn preview(&self) -> Option<&Preview> {
        self.card.as_deref().filter(|p| p.active)
    }
}

impl Agenda {
    pub(super) fn day_opener(&self) -> Option<(u64, peel::ButtonBinding)> {
        if self.mode != Mode::Day {
            return None;
        }
        let Form::Event(f) = self.form.as_ref()? else {
            return None;
        };
        let card = f.preview()?;
        if !card.current(self) {
            return None;
        }
        let index = self.targets.iter().position(|t| match *t {
            Target::Event(i) => !card.provider && self.events[i].id == card.event.id,
            Target::Provider(i) => card.provider && self.provider[i].id == card.event.id,
            _ => false,
        })?;
        Some((self.rows.items()[index].id, card.binding.clone()))
    }

    pub(crate) fn card_anchor(&mut self) -> Option<peel::ButtonBinding> {
        if self.confirm {
            return None;
        }
        let Form::Event(f) = self.form.as_ref()? else {
            return None;
        };
        let card = f.preview()?;
        if !card.event.all_day {
            self.reveal_hour = self.blocks.segment_hour(&card.binding);
        }
        Some(card.binding.clone())
    }

    pub(crate) fn reanchor_card(&mut self, opener: Option<(Key, Rect)>) {
        if let Some(Form::Event(f)) = &mut self.form {
            if let Some(card) = f.card.as_deref_mut() {
                card.anchor = opener.map(|(_, rect)| rect);
                card.origin = opener.map_or(
                    if self.mode == Mode::Month {
                        Self::month_date_origin(card.origin).unwrap_or("agenda-new")
                    } else if self.narrow && self.mode == Mode::Day {
                        "agenda-list"
                    } else {
                        "calendar-grid-events"
                    },
                    |(key, _)| key,
                );
            }
        }
    }

    pub(crate) fn event_card_open(&self) -> bool {
        !self.confirm && matches!(&self.form,Some(Form::Event(f)) if f.preview().is_some())
    }
}

impl Sidebar {
    pub(super) fn open_agenda_row(
        &mut self,
        key: u64,
        origin: Option<(Key, peel::ButtonBinding)>,
        meetings: bool,
        cx: &mut Context<Action>,
    ) {
        let a = &mut self.dock.agenda;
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
                self.show_task_by_index(id, cx);
                return;
            }
        };
        let Some(mut form) = form else { return };
        if let (Some((origin, binding)), Form::Event(f)) =
            (origin.filter(|_| cfg!(target_os = "macos")), &mut form)
        {
            let (raw, task) = if f.read_only {
                (provider_event(a, &f.event.id).cloned(), None)
            } else {
                (
                    None,
                    source_task(&self.dock.board.items, &f.event.id).map(|(_, id)| id.to_owned()),
                )
            };
            f.card = Some(Box::new(Preview {
                origin,
                anchor: cx.button_anchor(),
                binding,
                event: f.event.clone(),
                provider: f.read_only,
                raw,
                task,
                active: true,
                opening: false,
            }));
        }
        a.begin(form, cx);
        if meetings {
            self.inspect_note(cx);
        }
    }

    pub(super) fn handle_calendar_card(&mut self, cmd: &Edit, cx: &mut Context<Action>) -> bool {
        let a = &mut self.dock.agenda;
        let Some(Form::Event(form)) = a.form.as_ref() else {
            return false;
        };
        let Some(card) = form.preview() else {
            return false;
        };
        if matches!(cmd, Edit::Cancel) {
            if a.confirm {
                a.confirm = false;
                cx.focus("calendar-card-delete");
            } else {
                a.finish_editor(cx);
            }
            return true;
        }
        if a.confirm {
            return !matches!(cmd, Edit::Confirm);
        }
        let Edit::Card(owner, command) = *cmd else {
            return true;
        };
        if owner != a.editor_id {
            return true;
        }
        if !card.current(a) {
            a.error = Some("Event changed. Close and reopen it.");
            return true;
        }
        a.error = None;
        let Some(Form::Event(form)) = a.form.as_mut() else {
            return true;
        };
        let Some(card) = form.card.as_deref_mut() else {
            return true;
        };
        match command {
            Command::Details => {
                let focus = if card.provider {
                    "agenda-cancel"
                } else {
                    "agenda-title"
                };
                card.active = false;
                cx.focus(focus);
            }
            Command::Delete if !card.provider => {
                a.confirm = true;
                cx.focus("agenda-cancel");
            }
            Command::Task if !card.provider => {
                let Some((index, _)) = source_task(&self.dock.board.items, &card.event.id)
                    .filter(|(_, id)| Some(*id) == card.task.as_deref())
                else {
                    a.error = Some("Linked task changed. Close and reopen this event.");
                    return true;
                };
                a.finish_editor(cx);
                self.show_task_by_index(index as u64, cx);
            }
            Command::Visit if !card.opening => {
                let (Some(service), Some(url)) = (self.panel.service.clone(), card.provider_link())
                else {
                    return true;
                };
                let url = url.to_owned();
                if cx.submit(LINK, move || {
                    edit(Edit::Card(
                        owner,
                        Command::Opened(service.open_preview(&url).is_ok()),
                    ))
                }) {
                    card.opening = true;
                } else {
                    a.error = Some("A calendar link is already opening.");
                }
            }
            Command::Opened(ok) if card.opening => {
                card.opening = false;
                if !ok {
                    a.error = Some("Couldn’t open Google Calendar.");
                }
            }
            _ => {}
        }
        true
    }
}
