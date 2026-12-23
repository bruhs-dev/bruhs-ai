use super::*;
use bruhs_models::{CaptureKind as Kind, CaptureRecord, EpochMs};
use bruhs_ui::calendar::PersistedCalendarEvent as Appointment;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

mod store;
pub(super) use store::contact;
mod view;

const TEXT: Key = "capture-text";
const SAVE: Key = "capture-write";

#[derive(Clone)]
pub(crate) enum Edit {
    Open(Key),
    Kind(Kind),
    Text(String),
    Save,
    Saved(u64, Result<Arc<Receipt>, &'static str>),
    Cancel,
}

pub(crate) enum Receipt {
    Task(Arc<Task>),
    Event(Appointment),
    Saved(Kind),
    Revised,
}

struct Submission {
    path: PathBuf,
    record: CaptureRecord,
    original: Option<CaptureRecord>,
    result: OnceLock<Result<Arc<Receipt>, &'static str>>,
}

impl Submission {
    fn finish(&self) -> Result<Arc<Receipt>, &'static str> {
        self.result
            .get_or_init(|| {
                store::save(&self.path, self.record.clone(), self.original.as_ref()).map(Arc::new)
            })
            .clone()
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        if let Some(job) = self.pending.take() {
            if let Err(error) = job.finish() {
                eprintln!("Could not save capture before closing. {error}");
            }
        }
    }
}

pub(super) struct Form {
    id: u64,
    origin: Key,
    kind: Kind,
    original: Option<super::search::SavedCapture>,
    text: String,
    pending: Option<Arc<Submission>>,
    error: Option<&'static str>,
}

fn edit(command: Edit) -> Action {
    action(Event::Capture(command))
}

impl Sidebar {
    pub(crate) fn can_capture(&self) -> bool {
        self.dock.library.available()
            && self.dock.library.writable
            && !self
                .live
                .as_ref()
                .is_some_and(|live| live.read_only_store())
            && !self.dock.open()
    }

    pub(crate) fn capture_shortcut(&self, focus: Option<Key>) -> Action {
        edit(Edit::Open(focus.unwrap_or(self.dock.page.focus())))
    }

    pub(super) fn open_capture_form(
        &mut self,
        origin: Key,
        original: Option<super::search::SavedCapture>,
        cx: &mut Context<Action>,
    ) {
        if !self.can_capture() {
            return;
        }
        self.dock.capture_id += 1;
        self.dock.capture = Some(Form {
            id: self.dock.capture_id,
            origin,
            kind: original.as_ref().map_or(Kind::Task, |t| t.record.kind),
            text: original
                .as_ref()
                .map_or_else(String::new, |t| t.record.content()),
            original,
            pending: None,
            error: None,
        });
        cx.focus(TEXT);
    }

    pub(super) fn capture_event(&mut self, command: Edit, cx: &mut Context<Action>) {
        if let Edit::Open(origin) = command {
            return self.open_capture_form(origin, None, cx);
        }
        let Some(form) = self.dock.capture.as_mut() else {
            return;
        };
        let origin = form.origin;
        match command {
            Edit::Saved(id, result) if form.id == id && form.pending.is_some() => {
                form.pending = None;
                match result {
                    Err(error) => {
                        form.error = Some(error);
                        cx.focus(TEXT);
                    }
                    Ok(receipt) => {
                        self.dock.capture = None;
                        self.apply_capture(receipt.as_ref(), cx);
                        cx.focus_first_available(vec![
                            origin,
                            self.dock.page.focus(),
                            "filter",
                            "apps",
                        ]);
                    }
                }
            }
            _ if form.pending.is_some() => {}
            Edit::Kind(_) if form.original.is_some() => {}
            Edit::Kind(kind) => {
                form.kind = kind;
                form.error = None;
                cx.focus(TEXT);
            }
            Edit::Text(text) => {
                form.text = text;
                form.error = None;
            }
            Edit::Save => {
                if form
                    .original
                    .as_ref()
                    .is_some_and(|t| self.dock.library.source.as_ref() != Some(&t.path))
                {
                    form.error = Some("The workspace changed. Copy your edits before closing.");
                    cx.focus(TEXT);
                    return;
                }
                let Some(path) = self.dock.library.source.clone() else {
                    return;
                };
                if !self.dock.library.writable
                    || self
                        .live
                        .as_ref()
                        .is_some_and(|live| live.read_only_store())
                {
                    return;
                }
                let Ok(record) =
                    CaptureRecord::new(form.kind, &form.text, EpochMs::now().as_millis())
                else {
                    form.error = Some("Capture text is required.");
                    cx.focus(TEXT);
                    return;
                };
                let id = form.id;
                form.error = None;
                let job = Arc::new(Submission {
                    path,
                    record,
                    original: form.original.as_ref().map(|t| t.record.clone()),
                    result: OnceLock::new(),
                });
                let worker = job.clone();
                if cx.submit(SAVE, move || edit(Edit::Saved(id, worker.finish()))) {
                    form.pending = Some(job);
                } else {
                    form.error = Some("Another capture is saving. Try again in a moment.");
                }
            }
            Edit::Cancel => {
                self.dock.capture = None;
                cx.focus_first_available(vec![origin, self.dock.page.focus(), "filter", "apps"]);
            }
            Edit::Saved(..) | Edit::Open(_) => {}
        }
    }

    fn apply_capture(&mut self, receipt: &Receipt, cx: &mut Context<Action>) {
        let page = self.dock.page;
        match receipt {
            Receipt::Task(task) => {
                Arc::make_mut(&mut self.dock.board.items).push(task.clone());
                self.dock.board.refresh();
            }
            Receipt::Event(event) => {
                Arc::make_mut(&mut self.dock.agenda.events).push(event.clone())
            }
            Receipt::Saved(Kind::Contact) if page == Page::People => {
                self.library_event(library::Edit::Reload, cx)
            }
            Receipt::Saved(Kind::Note) if page == Page::Knowledge => {
                self.library_event(library::Edit::Reload, cx)
            }
            Receipt::Saved(Kind::MessageDraft) => self.local_captured(cx),
            Receipt::Saved(_) | Receipt::Revised => {}
        }
        if page.agenda() && matches!(receipt, Receipt::Task(_) | Receipt::Event(_)) {
            self.dock
                .agenda
                .refresh(page == Page::Meetings, &self.dock.board.items);
        }
        if page == Page::Search {
            self.open_search(cx);
        }
    }
}

#[cfg(test)]
mod tests;
