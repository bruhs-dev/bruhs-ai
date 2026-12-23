use super::*;
use bruhs_models::{
    calendar::sync::{
        google_account_of_calendar, google_event_position, upsert_google_event, visible_events,
    },
    should_defer_remote_event, Calendar, ConflictResolution, GoogleCalendarSyncState,
    SchedulingConflict,
};
use std::collections::HashMap;

#[derive(Clone)]
pub(crate) struct Command {
    id: Arc<str>,
    binding: peel::ButtonBinding,
    choice: Choice,
}

#[derive(Clone, Copy)]
enum Choice {
    Next,
    Resolve(ConflictResolution),
}

fn synced(
    calendars: &[Calendar],
    accounts: &[GoogleCalendarSyncState],
    event: &CalendarEvent,
) -> Option<i64> {
    let id = google_account_of_calendar(calendars, event.calendar_id.as_deref());
    accounts
        .iter()
        .find(|a| a.account_id() == id)?
        .last_synced_at
}

fn local_matches(conflict: &SchedulingConflict, event: &CalendarEvent) -> bool {
    if conflict.event_id != event.id || conflict.event_title != event.title {
        return false;
    }
    let mut normalized;
    let event = if event.all_day {
        normalized = event.clone();
        normalized.normalize_provider_all_day(offset);
        &normalized
    } else {
        event
    };
    event.start_at_ms == conflict.local_start_at_ms && event.end_at_ms == conflict.local_end_at_ms
}

impl Agenda {
    pub(in crate::dock) fn receive_invitation(
        &mut self,
        calendars: &[Calendar],
        accounts: &[GoogleCalendarSyncState],
        mut remote: CalendarEvent,
    ) {
        if cfg!(target_os = "macos") {
            remote.normalize_provider_all_day(offset);
            if let Some(index) = remote.google_event_id.as_deref().and_then(|id| {
                google_event_position(
                    &self.google_events,
                    calendars,
                    remote.calendar_id.as_deref(),
                    id,
                )
            }) {
                let mut local = self.google_events[index].clone();
                local.normalize_provider_all_day(offset);
                let previous = self
                    .preferences
                    .conflicts
                    .iter()
                    .rev()
                    .find(|c| c.event_id == local.id);
                if previous.is_some_and(|c| {
                    c.resolution == Some(ConflictResolution::KeepLocal)
                        && local_matches(c, &local)
                        && c.remote_start_at_ms == remote.start_at_ms
                        && c.remote_end_at_ms == remote.end_at_ms
                        && c.remote.as_ref().is_some_and(|r| {
                            r.title == remote.title
                                && r.notes == remote.notes
                                && r.updated_at == Some(remote.updated_at)
                        })
                }) {
                    return;
                }
                let pending = previous.filter(|c| c.resolution.is_none());
                if let Some(conflict) = pending {
                    if !local_matches(conflict, &local)
                        || conflict
                            .remote
                            .as_ref()
                            .and_then(|r| r.updated_at)
                            .is_some_and(|stamp| stamp > remote.updated_at)
                    {
                        return;
                    }
                }
                if pending.is_some()
                    || should_defer_remote_event(
                        &local,
                        &remote,
                        synced(calendars, accounts, &remote),
                    )
                {
                    let now = EpochMs::now().as_millis();
                    let next = SchedulingConflict::detected(&local, &remote, now);
                    if pending.is_some_and(|c| {
                        c.remote == next.remote
                            && c.remote_start_at_ms == next.remote_start_at_ms
                            && c.remote_end_at_ms == next.remote_end_at_ms
                    }) {
                        return;
                    }
                    let prefs = Arc::make_mut(&mut self.preferences);
                    prefs
                        .conflicts
                        .retain(|c| c.resolution.is_some() || c.event_id != local.id);
                    prefs.conflicts.push(next);
                    prefs.updated_at_ms = now;
                    return;
                }
            }
        }
        upsert_google_event(Arc::make_mut(&mut self.google_events), calendars, remote);
    }

    pub(in crate::dock) fn remove_orphaned_conflicts(&mut self) {
        if !cfg!(target_os = "macos") || self.preferences.conflicts.is_empty() {
            return;
        }
        let valid = |c: &SchedulingConflict| {
            c.resolution.is_some() || self.google_events.iter().any(|e| e.id == c.event_id)
        };
        if !self.preferences.conflicts.iter().all(valid) {
            let prefs = Arc::make_mut(&mut self.preferences);
            prefs.conflicts.retain(valid);
            prefs.updated_at_ms = EpochMs::now().as_millis();
        }
    }

    fn reviews(
        &self,
        calendars: &[Calendar],
        accounts: &[GoogleCalendarSyncState],
    ) -> Vec<(usize, usize)> {
        if !cfg!(target_os = "macos")
            || !self
                .preferences
                .conflicts
                .iter()
                .any(|c| c.resolution.is_none())
        {
            return Vec::new();
        }
        let conflicts = &self.preferences.conflicts;
        let mut ids = HashSet::new();
        let mut duplicates = HashSet::new();
        let mut unique = HashMap::new();
        for c in conflicts {
            if !ids.insert(c.id.as_str()) {
                duplicates.insert(c.id.as_str());
            }
            if c.resolution.is_none() {
                unique
                    .entry(c.event_id.as_str())
                    .and_modify(|n| *n = false)
                    .or_insert(true);
            }
        }
        let mut positions = HashMap::new();
        for (i, event) in self.google_events.iter().enumerate() {
            if let Some(single) = unique.get_mut(event.id.as_str()) {
                if positions.insert(event.id.as_str(), i).is_some() {
                    *single = false;
                }
            }
        }
        let visible: HashSet<_> = visible_events(&self.google_events, calendars, accounts)
            .filter(|e| unique.get(e.id.as_str()) == Some(&true))
            .map(|e| e.id.as_str())
            .collect();
        conflicts
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                if c.resolution.is_some()
                    || c.id.is_empty()
                    || c.event_id.is_empty()
                    || duplicates.contains(c.id.as_str())
                    || !visible.contains(c.event_id.as_str())
                {
                    return None;
                }
                let j = *positions.get(c.event_id.as_str())?;
                local_matches(c, &self.google_events[j]).then_some((i, j))
            })
            .collect()
    }
}

fn span(start: f64, end: f64) -> Option<(DateTime, DateTime)> {
    let convert = |value: f64| wall(EpochMs::saturating_from_f64(value).as_millis());
    (start.is_finite() && end.is_finite() && start < end)
        .then_some((convert(start)?, convert(end)?))
}

fn local_copy(c: &SchedulingConflict, original: &CalendarEvent) -> Option<Appointment> {
    let (start, end) = span(c.local_start_at_ms, c.local_end_at_ms)?;
    Some(Appointment {
        id: Uuid::new_v4().to_string(),
        title: format!("{} (local copy)", c.event_title),
        start_at: start.format(STORED).to_string(),
        end_at: end.format(STORED).to_string(),
        all_day: original.all_day,
        color: Some("persimmon".into()),
        notes: Some(
            original
                .notes
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Preserved during remote calendar conflict")
                .to_owned(),
        ),
        start_at_ms: Some(EpochMs::saturating_from_f64(c.local_start_at_ms).as_millis()),
        end_at_ms: Some(EpochMs::saturating_from_f64(c.local_end_at_ms).as_millis()),
    })
}

impl Sidebar {
    fn can_review(&self) -> bool {
        !self
            .live
            .as_ref()
            .is_some_and(|live| live.read_only_store())
            && (self.workspace_copy.is_some()
                || !self.dock.library.available()
                || self.local_writable())
    }

    pub(super) fn calendar_reviews(&self) -> Vec<(usize, usize)> {
        let inbox = &self.dock.inbox;
        self.dock.agenda.reviews(&inbox.calendars, &inbox.google)
    }

    pub(super) fn resolve_invitation(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if matches!(cmd.choice, Choice::Resolve(_)) && !self.can_review() {
            return;
        }
        let reviews = self.calendar_reviews();
        let a = &mut self.dock.agenda;
        let position = a.review.min(reviews.len().saturating_sub(1));
        let Some(&(index, event)) = reviews.get(position) else {
            return;
        };
        let conflict = &a.preferences.conflicts[index];
        if cmd.binding != a.review_binding || cmd.id.as_ref() != conflict.id {
            return;
        }
        let Choice::Resolve(resolution) = cmd.choice else {
            a.review = (position + 1) % reviews.len();
            a.review_binding = Default::default();
            cx.focus("calendar-conflict-local-0");
            return;
        };
        let inbox = &self.dock.inbox;
        let local = if resolution == ConflictResolution::DuplicateLocal {
            let Some(copy) = local_copy(conflict, &a.google_events[event]) else {
                return;
            };
            Some(copy)
        } else {
            None
        };
        let accepted = resolution != ConflictResolution::KeepLocal;
        if accepted {
            if span(conflict.remote_start_at_ms, conflict.remote_end_at_ms).is_none() {
                return;
            }
            let event = &mut Arc::make_mut(&mut a.google_events)[event];
            conflict.apply_remote(event, synced(&inbox.calendars, &inbox.google, event));
        }
        let prefs = Arc::make_mut(&mut a.preferences);
        prefs.conflicts[index].resolution = Some(resolution);
        prefs.updated_at_ms = EpochMs::now().as_millis();
        if let Some(copy) = self.workspace_copy.as_mut() {
            copy.save_conflict(
                a.preferences.clone(),
                accepted.then_some(&a.google_events[event]),
                local.as_ref(),
                cx,
            );
        }
        if let Some(event) = local {
            Arc::make_mut(&mut a.events).push(event);
        }
        a.review = position.min(reviews.len().saturating_sub(2));
        a.project_provider(&inbox.calendars, &inbox.google);
        a.refresh(false, &self.dock.board.items);
        self.schedule_checkpoint(cx, false);
        cx.focus_first_available(vec![
            "calendar-conflict-local-0",
            "ask-agent-about-schedule",
            "calendar-rail",
        ]);
    }
}

pub(super) fn navigation(view: View<Action>, review: bool) -> View<Action> {
    if review {
        view.focus_group("calendar-change-review")
    } else {
        view
    }
}

pub(super) fn panel(view: View<Action>, review: bool) -> View<Action> {
    if review {
        navigation(
            view.accessibility("Calendar panel, invitation changes to review"),
            true,
        )
    } else {
        view
    }
}

fn when(start: f64, end: f64) -> (String, String) {
    let Some((s, e)) = span(start, end) else {
        return (String::new(), "Time unavailable".into());
    };
    let pattern = bruhs_ui::clock_format::pattern();
    let date = |d: DateTime| d.format("%b %-d, %Y").to_string();
    let end_date = if e.date() == s.date() {
        String::new()
    } else {
        format!("{} ", date(e))
    };
    (
        date(s),
        format!("{} – {end_date}{}", s.format(pattern), e.format(pattern)),
    )
}

impl Sidebar {
    pub(super) fn conflict_view(&self) -> Option<View<Action>> {
        use style::{small_button, small_width, Kind};
        use ConflictResolution::{AcceptRemote, DuplicateLocal, KeepLocal};
        let reviews = self.calendar_reviews();
        let a = &self.dock.agenda;
        let position = a.review.min(reviews.len().saturating_sub(1));
        let &(index, event) = reviews.get(position)?;
        let c = &a.preferences.conflicts[index];
        let theme = appearance::theme();
        let color = if theme.dark { 0xffb4bb } else { 0x8c2533 };
        let fill = appearance::overlay(theme.window, peel::Rgb::from_hex(0xf54c64), 8);
        let writable = self.can_review();
        let action = |choice| {
            edit(Edit::Conflict(Command {
                id: Arc::from(c.id.as_str()),
                binding: a.review_binding.clone(),
                choice,
            }))
        };
        let (day, local) = when(c.local_start_at_ms, c.local_end_at_ms);
        let (other, remote) = when(c.remote_start_at_ms, c.remote_end_at_ms);
        let title = &c.event_title;
        let incoming = c.remote.as_ref().map_or(title, |incoming| &incoming.title);
        let heading = if title == incoming {
            format!("{title} changed remotely.")
        } else {
            format!("{title} changed remotely to {incoming}.")
        };
        let mut body = Vec::new();
        let width = style::RAIL_CONTENT - 16;
        let mut height = 16;
        let mut line = |key, text: &str| {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let clipped = if text.chars().count() > 70 {
                format!("{}…", text.chars().take(68).collect::<String>())
            } else {
                text.clone()
            };
            let h = (style::lines(&clipped, width - 20, 11) * 33).div_ceil(2);
            body.push(style::note(key, &clipped, color, width - 20).accessibility(text));
            height += h;
        };
        line("calendar-conflict-title", &heading);
        if day == other {
            line("calendar-conflict-date", &day);
            line("calendar-conflict-local-time", &format!("Local {local}"));
            line("calendar-conflict-remote-time", &format!("Remote {remote}"));
        } else {
            line(
                "calendar-conflict-local-time",
                &format!("Local {day} {local}"),
            );
            line(
                "calendar-conflict-remote-time",
                &format!("Remote {other} {remote}"),
            );
        }
        if let Some(detail) = &c.remote {
            if detail.notes != a.google_events[event].notes {
                line(
                    "calendar-conflict-notes",
                    &format!(
                        "Remote notes — {}",
                        detail.notes.as_deref().unwrap_or("None")
                    ),
                );
            }
        }
        if !writable {
            line("calendar-conflict-readonly", "Read only");
        }
        let valid = span(c.remote_start_at_ms, c.remote_end_at_ms).is_some();
        let mut buttons = Vec::new();
        for (key, text, resolution) in [
            ("calendar-conflict-local-0", "Keep local", KeepLocal),
            ("calendar-conflict-remote-0", "Accept remote", AcceptRemote),
            ("calendar-conflict-both-0", "Keep both", DuplicateLocal),
        ] {
            let enabled = writable && (valid || resolution == KeepLocal);
            let button = small_button(
                key,
                text,
                action(Choice::Resolve(resolution)),
                Kind::Outline,
                enabled,
            )
            .focus_group("calendar-change-review")
            .button_binding(&a.review_binding)
            .accessibility(format!(
                "{text} for {title}, local {day} {local}, remote {incoming} {other} {remote}"
            ));
            buttons.push((button, small_width(text)));
        }
        if reviews.len() > 1 {
            let text = format!("Next {}/{}", position + 1, reviews.len());
            buttons.push((
                small_button(
                    "calendar-conflict-next",
                    &text,
                    action(Choice::Next),
                    Kind::Ghost,
                    true,
                )
                .focus_group("calendar-change-review")
                .button_binding(&a.review_binding)
                .accessibility(format!(
                    "Next conflict, {} of {}",
                    position + 1,
                    reviews.len()
                )),
                small_width(&text),
            ));
        }
        for row in style::wrap(buttons, 4, width) {
            body.push(spacer().height(4));
            body.push(row);
            height += 32;
        }
        Some(
            column(body)
                .gap(0)
                .padding(8)
                .height(height)
                .background(fill)
                .corner_radius(4),
        )
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
