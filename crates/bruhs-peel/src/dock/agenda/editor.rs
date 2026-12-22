use super::*;

pub(super) enum Form {
    Event(EventForm),
    Note(MeetingNoteDraft),
}

impl EventForm {
    pub(super) fn new(anchor: Date) -> Self {
        let current = cal::now();
        let start = if anchor == current.date() {
            cal::default_event_start(current)
        } else {
            cal::at_hour(anchor, 9)
        };
        Self::at(start)
    }
    pub(super) fn at(start: DateTime) -> Self {
        Self {
            quick: None,
            colors: false,
            picker: None,
            card: None,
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
    pub(super) fn from(event: &Appointment, read_only: bool) -> Option<Self> {
        let (start, end) = times(event)?;
        Some(Self {
            quick: None,
            colors: false,
            picker: None,
            card: None,
            event: event.clone(),
            start: cal::format_event_form_datetime(start),
            end: cal::format_event_form_datetime(end),
            existing: true,
            original_all_day: event.all_day,
            read_only,
        })
    }
    pub(super) fn prepare(&self) -> Result<(Appointment, Date), &'static str> {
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

impl Agenda {
    pub(crate) fn note_patch(note: &MeetingNote) -> serde_json::Value {
        let mut value = serde_json::json!(note);
        if note.recording_id.is_none() {
            value["recording_id"] = serde_json::Value::Null;
        }
        value
    }
    pub(super) fn begin(&mut self, form: Form, cx: &mut Context<Action>) {
        self.editor_id += 1;
        self.confirm = false;
        self.error = None;
        cx.focus(if let Form::Event(e) = &form {
            if let Some(preview) = e.preview() {
                preview.primary()
            } else if e.read_only {
                "agenda-cancel"
            } else {
                "agenda-title"
            }
        } else {
            "agenda-title"
        });
        if let Form::Note(draft) = &form {
            self.begin_filing(draft.id.clone(), draft.expected.is_none());
        }
        self.form = Some(form);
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
                    let patch = saved.as_ref().map(Self::note_patch);
                    writer.save_agenda("meeting_notes", &id, patch.as_ref(), cx);
                    if filed {
                        writer.save_meeting_folders(self.meeting_folders.clone(), cx);
                    }
                }
                self.query.clear();
            }
            Form::Event(f) => {
                self.upcoming = None;
                let id = &f.event.id;
                if f.card.as_ref().is_some_and(|p| !p.current(self)) {
                    return Err("Event changed. Close and reopen it before saving.");
                }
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
    pub(super) fn finish_editor(&mut self, cx: &mut Context<Action>) {
        let origin = match self.form.take() {
            Some(Form::Event(f)) => f
                .card
                .filter(|p| p.current(self) && !self.confirm)
                .map(|p| p.origin),
            _ => None,
        };
        self.confirm = false;
        self.error = None;
        if self.return_to_note(cx) {
            return;
        }
        let returning = self.link.editing();
        self.link.clear(cx);
        if returning {
            self.history.restore_focus(cx);
        } else if let Some(key) = self.grid_return.take() {
            cx.focus_first_available(vec![
                key,
                Self::month_date_origin(key).unwrap_or("calendar-grid-events"),
                "agenda-list",
                "agenda-new",
            ]);
        } else if let Some(origin) = origin {
            cx.focus_first_available(vec![
                origin,
                Self::month_date_origin(origin).unwrap_or("agenda-new"),
                "agenda-new",
            ]);
        } else {
            cx.focus("agenda-new");
        }
    }
}
impl Sidebar {
    pub(super) fn update_form(&mut self, cmd: Edit, meetings: bool, cx: &mut Context<Action>) {
        if self.dock.recording.reviewing() {
            return;
        }
        if self.handle_calendar_card(&cmd, cx) {
            return;
        }
        let writable = self.local_writable();
        let source = self.dock.library.source.clone();
        let read_only = !writable && source.is_some() && self.workspace_copy.is_none();
        let a = &mut self.dock.agenda;
        let filing = matches!(cmd, Edit::Cancel) && a.filing_changed();
        if let Some(form) = &mut a.form {
            if let Form::Event(f) = form {
                if f.read_only && !matches!(cmd, Edit::Cancel) {
                    return;
                }
                if cfg!(target_os = "macos")
                    && !f.read_only
                    && !a.confirm
                    && f.quick.is_none()
                    && f.handle_picker(a.editor_id, &cmd, cx)
                {
                    a.error = None;
                    return;
                }
                if f.colors && matches!(cmd, Edit::Cancel | Edit::Colors | Edit::Color(_)) {
                    match cmd {
                        Edit::Cancel | Edit::Colors => (),
                        Edit::Color(token)
                            if cal::EVENT_COLOR_OPTIONS.iter().any(|&(id, _)| id == token) =>
                        {
                            f.event.color = Some(token.into())
                        }
                        _ => return,
                    }
                    f.colors = false;
                    cx.focus("event-color-select");
                    return;
                }
                f.colors = false;
                if cfg!(target_os = "macos")
                    && matches!(cmd, Edit::Colors)
                    && !a.confirm
                    && f.quick.is_none()
                {
                    f.colors = true;
                    cx.focus("event-color-options");
                    return;
                }
            }
            if let Form::Note(note) = form {
                let scratch_edit = note.expected.is_none()
                    && note.recording_id.is_none()
                    && matches!(cmd, Edit::Title(_) | Edit::Body(_));
                if read_only && !scratch_edit && !matches!(cmd, Edit::Cancel) {
                    return;
                }
            }
            a.error = None;
            match cmd {
                Edit::MoreOptions => {
                    if let Form::Event(f) = form {
                        f.quick = None;
                        cx.focus("agenda-title");
                    }
                }
                Edit::Cancel if a.confirm => {
                    a.confirm = false;
                    cx.focus("agenda-title");
                }
                Edit::Cancel => {
                    if a.link.ask_discard(form, filing, cx) {
                        return;
                    }
                    a.finish_editor(cx);
                }
                Edit::Delete => {
                    a.confirm = true;
                    cx.focus("agenda-cancel");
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
                    if a.link.editing() {
                        if !writable {
                            a.error = Some(
                                "This workspace is read only. Copy your draft before closing.",
                            );
                            return;
                        }
                        if a.link.check_save(form, source, delete, cx) {
                            return;
                        }
                    }
                    self.apply_form(delete, meetings, cx);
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
        }
    }
    pub(super) fn apply_form(&mut self, delete: bool, meetings: bool, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        if let Err(message) = a.commit(delete, self.workspace_copy.as_mut(), cx) {
            a.error = Some(message);
            return;
        }
        if a.inline_note() {
            a.continue_note_edit(cx);
        } else {
            a.finish_editor(cx);
        }
        a.refresh(meetings, &self.dock.board.items);
        self.schedule_checkpoint(cx, false);
    }
}
