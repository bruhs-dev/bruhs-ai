use super::*;
use crate::meeting_actions::Host;
pub(super) use bruhs_models::logic::meeting_actions::Checkpoint;
use bruhs_models::{
    logic::meeting_actions::{Action as Change, ActionCheckpoints},
    LocalFocusObservation, MeetingStatus, SummaryGenerationRequest,
};

mod deletion;
pub(super) mod store;
mod view;
pub(super) const INSPECT: Key = "meeting-inspect";
const WRITE: Key = "meeting-owner-update";
const STALE: &str = "This recording changed. Reload Meetings before trying again.";
const INVALID: &str = "This saved request could not be verified. No action was taken.";
const FOCUS_ERROR: &str = "Saved app context couldn’t be read. Reopen this meeting to retry.";

#[derive(Default)]
pub(super) struct State {
    session: Arc<()>,
    removal: Option<Arc<()>>,
    pub(super) more: bool,
    pub(super) busy: bool,
    context: Option<Result<Arc<[LocalFocusObservation]>, ()>>,
    message: Option<&'static str>,
    foreign: Option<SummaryGenerationRequest>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Intent {
    More,
    Chat,
    Check,
    Skip,
    Generate,
    Extract,
    Load,
    Cancel,
}

#[derive(Clone)]
pub(crate) struct Edit {
    row: u64,
    session: Arc<()>,
    record: Arc<Record>,
    event: Event,
}
#[derive(Clone)]
enum Event {
    Click(Intent),
    Remove(deletion::Step),
    Preview(Result<Arc<detail::Recording>, ()>),
    Read(Result<Arc<[LocalFocusObservation]>, ()>),
    Completed(Arc<Outcome>),
}

struct Outcome {
    record: Arc<Record>,
    message: &'static str,
    chat: bool,
    foreign: Option<SummaryGenerationRequest>,
}

impl Edit {
    fn emit(self, event: Event) -> Action {
        command(Command::Service(Edit { event, ..self }))
    }
}

fn observations(host: &dyn Host, meeting: &Meeting) -> Result<Arc<[LocalFocusObservation]>, ()> {
    let mut rows = host.local_focus(meeting).map_err(|_| ())?;
    let mut ids = HashSet::new();
    if rows.len() > bruhs_models::MAX_LOCAL_FOCUS_OBSERVATIONS
        || rows
            .iter()
            .any(|r| !r.is_valid() || r.meeting_id != meeting.id || !ids.insert(&r.id))
    {
        return Err(());
    }
    rows.sort_by(|a, b| (a.observed_at_ms, &a.id).cmp(&(b.observed_at_ms, &b.id)));
    Ok(rows.into())
}

impl detail::Detail {
    fn intent(&self, event: Intent) -> Edit {
        Edit {
            row: self.row,
            session: self.services.session.clone(),
            record: self.record.clone(),
            event: Event::Click(event),
        }
    }
    pub(super) fn inspect_saved(&mut self, library: &library::Library, cx: &mut Context<Action>) {
        let Some((path, host)) = library.source.clone().zip(library.meeting_host.clone()) else {
            return;
        };
        if !crate::speakers::valid_id(&self.record.id) || self.record.status == MeetingStatus::Live
        {
            return;
        }
        let ticket = self.intent(Intent::More);
        if self.showing {
            cx.latest(INSPECT, move || {
                let rows = if store::matches(&path, &ticket.record) {
                    observations(host.as_ref(), &ticket.record)
                } else {
                    Err(())
                };
                ticket.emit(Event::Read(rows))
            });
        } else {
            cx.latest(INSPECT, move || {
                let recording = detail::load(&path, &ticket.record.id, ticket.record.started)
                    .and_then(|r| {
                        if r.meeting == ticket.record.source {
                            Ok(r)
                        } else {
                            Err(())
                        }
                    });
                ticket.emit(Event::Preview(recording))
            });
        }
    }
}

impl History {
    pub(super) fn replace_meeting(&mut self, before: &Arc<Record>, after: &Arc<Record>) {
        if Arc::ptr_eq(before, after) {
            return;
        }
        if let Some(Ok(rows)) = &mut self.result {
            let data = Arc::make_mut(rows);
            #[cfg(target_os = "macos")]
            cards::update_rows(
                data,
                self.section.unwrap_or(Section::All),
                &mut self.next,
                before,
                after,
            );
            for item in &mut data.links {
                if let Link::Meeting(record) = item {
                    if Arc::ptr_eq(record, before) {
                        *record = after.clone();
                    }
                }
            }
        }
    }
}

impl Sidebar {
    pub(super) fn meeting_controls(&self, record: &Record) -> bool {
        self.local_writable()
            && self.workspace_copy.is_none()
            && self.dock.library.meeting_host.is_some()
            && crate::speakers::valid_id(&record.id)
            && record.status != MeetingStatus::Live
            && record.checkpoint.is_ok()
    }

    pub(super) fn meeting_service(&mut self, ticket: Edit, cx: &mut Context<Action>) {
        let can_write = self.meeting_controls(&ticket.record);
        let can_chat = self.allows_general_chat() && can_write;
        let modal = self.dock.open()
            || self.dock.agenda.link.editing()
            || self.menu.is_some()
            || self.picker.is_some();
        let h = &mut self.dock.agenda.history;
        if let Event::Completed(outcome) = &ticket.event {
            h.replace_meeting(&ticket.record, &outcome.record);
        }
        let Some(detail) = h
            .summary
            .as_mut()
            .filter(|d| d.saved && d.row == ticket.row && Arc::ptr_eq(&d.record, &ticket.record))
        else {
            return;
        };
        if !Arc::ptr_eq(&detail.services.session, &ticket.session) {
            if let Event::Completed(outcome) = ticket.event {
                detail.set_record(outcome.record.clone());
                detail.inspect_saved(&self.dock.library, cx);
            }
            return;
        }
        if let Event::Remove(step) = ticket.event.clone() {
            self.remove_meeting(ticket, step, can_write, modal, cx);
            return;
        }
        let state = &mut detail.services;
        match &ticket.event {
            Event::Remove(_) => {}
            Event::Preview(transcript) => {
                let Ok(recording) = transcript else {
                    state.context = Some(Err(()));
                    return;
                };
                detail.preview_saved(recording);
                if let Some(host) = self.dock.library.meeting_host.clone().filter(|_| can_write) {
                    cx.latest(INSPECT, move || {
                        let context = observations(host.as_ref(), &ticket.record);
                        ticket.emit(Event::Read(context))
                    });
                }
            }
            Event::Read(context) => {
                state.context = Some(context.clone());
            }
            Event::Completed(outcome) => {
                state.busy = false;
                state.message = Some(if outcome.chat && modal {
                    "The meeting chat is linked. Choose Chat to open it."
                } else {
                    outcome.message
                });
                state.foreign = outcome.foreign.clone();
                let inspect = state.context.is_none() && !outcome.chat;
                let regenerate = detail.record.summary != outcome.record.summary;
                detail.set_record(outcome.record.clone());
                if inspect {
                    detail.inspect_saved(&self.dock.library, cx);
                }
                if regenerate {
                    if let Some(path) = &self.dock.library.source {
                        detail.inspect_decisions(path, cx);
                    }
                }
                if modal {
                    return;
                }
                if outcome.chat && can_chat {
                    let title = detail.record.title.clone();
                    h.clear(cx);
                    self.scope.clear();
                    self.create_thread(None, cx);
                    if let Some(thread) = self.threads.get_mut(&self.current) {
                        thread.title = title;
                    }
                    self.refresh();
                    self.schedule_checkpoint(cx, false);
                } else {
                    cx.announce(outcome.message);
                    detail.restore_focus(cx);
                }
            }
            Event::Click(intent) => {
                if modal || state.busy || !can_write {
                    return;
                }
                if *intent == Intent::More {
                    if detail.record.checkpoint != Ok(None) || state.foreign.is_some() {
                        return;
                    }
                    state.more = !state.more;
                    detail.showing = false;
                    cx.focus(if state.more {
                        "meeting-check"
                    } else {
                        "meeting-more"
                    });
                    return;
                }
                if *intent == Intent::Chat && !can_chat {
                    return;
                }
                let Some((path, host)) = self
                    .dock
                    .library
                    .source
                    .clone()
                    .zip(self.dock.library.meeting_host.clone())
                else {
                    return;
                };
                let intent = *intent;
                let foreign = state.foreign.clone();
                let extract = self
                    .dock
                    .meetings
                    .prefs
                    .as_ref()
                    .is_some_and(|p| p.personality.extract_observations);
                if cx.submit(WRITE, move || {
                    let result = store::perform(
                        &path,
                        host.as_ref(),
                        &ticket.record,
                        intent,
                        extract,
                        foreign,
                    );
                    ticket.emit(Event::Completed(Arc::new(result)))
                }) {
                    state.busy = true;
                    state.more = false;
                    state.message = Some("Working on this meeting…");
                    detail.restore_focus(cx);
                } else {
                    cx.announce("Another meeting request is in progress.");
                }
            }
        }
    }
}
