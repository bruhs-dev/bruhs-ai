use super::*;
mod detail;
mod inline;
mod retained;
use bruhs_models::Meeting;
use std::path::PathBuf;

const APPLIED: &str =
    "Changes applied locally. Check workspace save status before closing the app.";
const READ: Key = "note-recording-read";
const CANCEL: Key = "note-recording-cancel";
const KEEP: Key = "note-keep-editing";
const STALE:&str="The recording changed or is unavailable. Your draft is safe. Retry or remove the recording link.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Create(u64),
    Check,
    Show,
    Save,
}

#[derive(Clone)]
pub(crate) enum Command {
    Save(u64),
    Close(u64),
    Delete(u64),
    DecideDelete(u64, bool),
    Pause(u64),
    Resume(u64),
    Edit(u64, bool),
    Back(u64),
    New(u64),
    Loaded(u64, Option<Arc<Meeting>>),
    Remove(u64),
    Restore(u64),
    Show(u64),
    Keep(u64),
    Discard(u64),
    Cancel(u64),
}

fn action(cmd: Command) -> Action {
    edit(Edit::Link(cmd))
}

pub(super) fn new_action(row: u64) -> Action {
    action(Command::New(row))
}

#[derive(Default)]
pub(super) struct State {
    retained: Option<retained::Retained>,
    workspace: Option<PathBuf>,
    detail: Option<detail::Detail>,
    origin: Option<String>,
    pending: Option<Purpose>,
    sequence: u64,
    available: Option<(String, f64)>,
    discard: bool,
    review: u64,
    applied_editor: Option<u64>,
}

impl State {
    pub(super) fn editing(&self) -> bool {
        self.origin.is_some()
    }
    pub(super) fn blocked(&self) -> bool {
        self.discard || matches!(self.pending,Some(purpose) if purpose!=Purpose::Check)
    }
    pub(super) fn clear(&mut self, cx: &mut Context<Action>) {
        if self.pending.is_some() {
            cx.cancel(READ);
        }
        *self = Self {
            retained: self.retained.take(),
            review: self.review,
            sequence: self.sequence.wrapping_add(1),
            ..Self::default()
        };
    }

    fn load(
        &mut self,
        path: PathBuf,
        id: String,
        started: Option<f64>,
        purpose: Purpose,
        cx: &mut Context<Action>,
    ) {
        self.pending = Some(purpose);
        self.sequence = self.sequence.wrapping_add(1);
        let sequence = self.sequence;
        cx.latest(READ, move || {
            action(Command::Loaded(sequence, recording(&path, &id, started)))
        });
        if purpose != Purpose::Check {
            cx.focus(CANCEL);
        }
    }

    pub(super) fn check_save(
        &mut self,
        form: &Form,
        path: Option<PathBuf>,
        delete: bool,
        cx: &mut Context<Action>,
    ) -> bool {
        let Form::Note(note) = form else {
            return false;
        };
        let Some(id) = note.recording_id.clone() else {
            return false;
        };
        if delete {
            return false;
        }
        if let (Some(path), Some((_, started))) = (path, &self.available) {
            self.load(path, id, Some(*started), Purpose::Save, cx);
        } else {
            cx.announce(STALE);
        }
        true
    }

    pub(super) fn ask_discard(
        &mut self,
        form: &Form,
        filing: bool,
        cx: &mut Context<Action>,
    ) -> bool {
        if matches!(form, Form::Note(note) if self.dirty(note, filing)) {
            self.review = self.review.wrapping_add(1);
            self.discard = true;
            cx.focus(KEEP);
            return true;
        }
        false
    }

    fn dirty(&self, note: &MeetingNoteDraft, filing: bool) -> bool {
        let dirty = if let Some(original) = &note.expected {
            note.title != original.title
                || note.body != original.body
                || note.recording_id != original.recording_id
        } else {
            !note.title.is_empty() || !note.body.is_empty()
        };
        dirty || filing && (self.editing() || self.detail.is_some() || note.recording_id.is_some())
    }

    pub(super) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if !self.blocked() {
            return None;
        }
        let (heading_text, dismiss, controls) = if self.discard {
            let keep = action(Command::Keep(self.review));
            let mut choices = vec![button(KEEP, "Keep editing", keep.clone())];
            if self.detail.is_some() {
                choices.push(
                    button(
                        "note-pause",
                        "Keep draft",
                        action(Command::Pause(self.review)),
                    )
                    .accessibility("Keep draft until the app closes"),
                );
            }
            choices.push(appearance::destructive(
                "note-discard",
                "Discard",
                action(Command::Discard(self.review)),
            ));
            ("Discard changes to this note?", keep, row(choices).gap(8))
        } else {
            let cancel = action(Command::Cancel(self.sequence));
            (
                "Checking the saved recording…",
                cancel.clone(),
                button(CANCEL, "Cancel", cancel),
            )
        };
        let retain = self.discard && self.detail.is_some();
        let width = (bounds.width - 24.).clamp(0., if retain { 448. } else { 390. });
        let height = (bounds.height - 24.).clamp(0., if retain { 148. } else { 112. });
        let mut body = vec![heading("note-check-title", heading_text).height(30)];
        if retain {
            body.push(
                label(
                    "note-draft-lifetime",
                    "Kept drafts last until you close the app.",
                )
                .height(24),
            );
        }
        body.push(controls.height(34));
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .gap(12)
                .padding(16)
                .background(appearance::theme().surface)
                .corner_radius(12),
            dismiss,
        })
    }

    pub(super) fn controls(
        &self,
        note: &MeetingNoteDraft,
        id: u64,
        writable: bool,
        fields: &mut Vec<View<Action>>,
    ) {
        if let Some(recording) = &note.recording_id {
            let caption = if self.pending == Some(Purpose::Check) {
                "Checking recording…".into()
            } else {
                self.available.as_ref().map_or_else(
                    || format!("Recording unavailable · {recording}"),
                    |(title, started)| {
                        let date = history::recorded_at(*started);
                        let detail = if date.is_empty() {
                            recording.as_str()
                        } else {
                            &date
                        };
                        format!("Recording · {detail} · {title}")
                    },
                )
            };
            fields.push(label("note-recording-title", caption).height(24));
            let mut buttons = Vec::new();
            if !self.editing() {
                buttons.push(
                    button("note-recording", "Recording", action(Command::Show(id)))
                        .enabled(self.available.is_some()),
                );
            }
            if writable {
                buttons.push(button(
                    "note-unlink",
                    "Remove recording link",
                    action(Command::Remove(id)),
                ));
            }
            fields.push(row(buttons).gap(8).height(32));
        } else if self.editing()
            || note
                .expected
                .as_ref()
                .is_some_and(|note| note.recording_id.is_some())
        {
            fields
                .push(label("note-unlinked", "Link removed from draft. Save to apply.").height(22));
            fields.push(
                button(
                    "note-restore-link",
                    "Restore recording link",
                    action(Command::Restore(id)),
                )
                .height(32),
            );
        }
    }
}

impl Agenda {
    pub(super) fn deletion_decision(&self, delete: bool) -> Action {
        if self.confirm && self.viewing_note() {
            action(Command::DecideDelete(self.link.review, delete))
        } else {
            edit(if delete { Edit::Confirm } else { Edit::Cancel })
        }
    }

    fn note_recording(&self) -> Option<&str> {
        match &self.form {
            Some(Form::Note(note)) => note.recording_id.as_deref(),
            Some(Form::Event(_)) => None,
            None => self.saved_note()?.recording_id.as_deref(),
        }
    }

    pub(super) fn dismiss_note_navigation(&mut self, cmd: &Edit, cx: &mut Context<Action>) {
        if (self.form.is_none() || self.inline_note())
            && matches!(
                cmd,
                Edit::Calendar
                    | Edit::Meetings
                    | Edit::Search(_)
                    | Edit::Upcoming { .. }
                    | Edit::New
            )
        {
            self.dismiss_note_page(cx);
        }
    }
}

impl Sidebar {
    pub(super) fn inspect_note(&mut self, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        if let (Some(id), Some(path)) = (
            a.note_recording().map(str::to_owned),
            self.dock.library.source.clone(),
        ) {
            a.link.load(path, id, None, Purpose::Check, cx);
        }
    }

    pub(super) fn note_link(&mut self, cmd: Command, cx: &mut Context<Action>) {
        let writable = self.local_writable();
        let path = self.dock.library.source.clone();
        let a = &mut self.dock.agenda;
        if a.viewing_note() && a.folder_open() && !matches!(cmd, Command::Loaded(..)) {
            return;
        }
        let recording = a.note_recording().map(str::to_owned);
        let inline = a.inline_note();
        let link = &mut a.link;
        match cmd {
            Command::Loaded(sequence, result) if sequence == link.sequence => {
                let Some(purpose) = link.pending.take() else {
                    return;
                };
                let Some(meeting) = result else {
                    match purpose {
                        Purpose::Create(_) => {
                            a.history.restore_focus(cx);
                            cx.announce("Recording unavailable. Refresh saved meetings.");
                        }
                        Purpose::Save | Purpose::Show => {
                            if a.form.is_none() {
                                link.available = None;
                                cx.focus("note-content");
                            } else {
                                a.error = Some(STALE);
                                cx.focus("agenda-title");
                            }
                        }
                        Purpose::Check => link.available = None,
                    }
                    return;
                };
                match purpose {
                    Purpose::Create(row)
                        if writable
                            && a.form.is_none()
                            && a.history.recording(row)
                                == Some((&meeting.id, meeting.started_at_ms)) =>
                    {
                        link.origin = Some(meeting.id.clone());
                        link.available = Some((meeting.title.clone(), meeting.started_at_ms));
                        a.begin(
                            Form::Note(MeetingNoteDraft::new(Some(meeting.id.clone()))),
                            cx,
                        );
                    }
                    Purpose::Check if recording.as_ref() == Some(&meeting.id) => {
                        link.available = Some((meeting.title.clone(), meeting.started_at_ms));
                    }
                    Purpose::Show if recording.as_ref() == Some(&meeting.id) => {
                        a.history.preview(Arc::unwrap_or_clone(meeting), cx);
                    }
                    Purpose::Save
                        if writable
                            && link.origin.as_deref() == Some(&meeting.id)
                            && matches!(&a.form,Some(Form::Note(note)) if note.recording_id.as_ref()==Some(&meeting.id)) =>
                    {
                        self.apply_form(false, true, cx);
                    }
                    _ => cx.announce("The recording or workspace changed. No note was saved."),
                }
            }
            Command::Pause(review) if link.discard && review == link.review && writable => {
                if let Some(path) = link.workspace.clone() {
                    a.retain_note(path, cx);
                }
            }
            Command::Keep(review) if link.discard && review == link.review => {
                link.discard = false;
                cx.focus("agenda-title");
            }
            Command::Discard(review) if link.discard && review == link.review => {
                a.finish_editor(cx)
            }
            Command::Cancel(sequence)
                if !link.discard && link.blocked() && sequence == link.sequence =>
            {
                link.pending = None;
                cx.cancel(READ);
                if a.form.is_some() {
                    cx.focus("agenda-title");
                } else if link.detail.is_some() {
                    cx.focus("note-recording");
                } else {
                    a.history.restore_focus(cx);
                }
            }
            Command::DecideDelete(review, delete)
                if review == link.review
                    && a.confirm
                    && link.detail.is_some()
                    && !link.blocked()
                    && (!delete || (writable && path == link.workspace)) =>
            {
                self.update_form(if delete { Edit::Confirm } else { Edit::Cancel }, true, cx);
            }
            _ if link.blocked()
                || a.confirm
                || (link.detail.is_some() && a.history.summary.is_some()) => {}
            Command::Resume(sequence) if sequence == link.sequence => self.resume_note(cx),
            Command::Back(editor) if editor == a.editor_id && (a.form.is_none() || inline) => {
                a.back_to_notes(cx)
            }
            Command::Save(editor) | Command::Close(editor) | Command::Delete(editor)
                if inline && editor == a.editor_id =>
            {
                let intent = match cmd {
                    Command::Close(_) => Edit::Cancel,
                    _ if !writable || path != link.workspace => return,
                    Command::Save(_) => Edit::Save,
                    _ => {
                        link.review = link.review.wrapping_add(1);
                        Edit::Delete
                    }
                };
                self.update_form(intent, true, cx);
            }
            Command::Edit(editor, folders) if inline && writable && editor == a.editor_id => {
                if !folders {
                    cx.focus("agenda-title");
                } else if a.meeting_folders.is_empty() {
                    a.create_note_folder(cx);
                } else {
                    cx.focus("note-folders");
                }
            }
            Command::Edit(editor, folders)
                if writable && editor == a.editor_id && a.form.is_none() =>
            {
                if link.retained.is_some() {
                    self.resume_note(cx);
                } else if folders && a.meeting_folders.is_empty() {
                    a.create_note_folder(cx);
                } else {
                    a.edit_saved_note(folders, cx)
                }
            }
            Command::New(_) if link.retained.is_some() => {
                cx.announce("Resume and finish your unsaved note first.")
            }
            Command::New(row) if writable && a.form.is_none() => {
                let (Some(path), Some((id, started))) = (path, a.history.recording(row)) else {
                    return;
                };
                link.load(path, id.into(), Some(started), Purpose::Create(row), cx);
            }
            Command::Show(editor)
                if a.editor_id == editor && !link.editing() && a.history.summary.is_none() =>
            {
                if let (Some(id), Some(path), Some((_, started))) =
                    (recording, path, &link.available)
                {
                    link.load(path, id, Some(*started), Purpose::Show, cx);
                }
            }
            Command::Remove(_) | Command::Restore(_)
                if !writable && path.is_some() && self.workspace_copy.is_none() => {}
            Command::Remove(editor)
                if a.editor_id == editor && (link.editing() || a.history.summary.is_none()) =>
            {
                if let Some(Form::Note(note)) = &mut a.form {
                    if link.pending == Some(Purpose::Check) {
                        cx.cancel(READ);
                        link.pending = None;
                    }
                    note.recording_id = None;
                    a.error = None;
                    cx.focus("note-restore-link");
                }
            }
            Command::Restore(editor)
                if a.editor_id == editor && (link.editing() || a.history.summary.is_none()) =>
            {
                if let Some(Form::Note(note)) = &mut a.form {
                    note.recording_id = link
                        .origin
                        .clone()
                        .or_else(|| note.expected.as_ref()?.recording_id.clone());
                    a.error = None;
                    if !link.editing() {
                        self.inspect_note(cx);
                    }
                    cx.focus("note-unlink");
                }
            }
            _ => {}
        }
    }
}

pub(super) fn recording(
    path: &std::path::Path,
    id: &str,
    started: Option<f64>,
) -> Option<Arc<Meeting>> {
    bruhs_models::ids::validate_id(id).ok()?;
    let meeting = library::meetings(path)
        .ok()?
        .into_iter()
        .find(|m| m.id == id)?;
    started
        .is_none_or(|t| t == meeting.started_at_ms)
        .then(|| Arc::new(meeting))
}
