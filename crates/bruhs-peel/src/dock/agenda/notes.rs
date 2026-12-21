use super::*;
use bruhs_models::Meeting;
use std::path::PathBuf;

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
    origin: Option<String>,
    pending: Option<Purpose>,
    sequence: u64,
    available: Option<(String, f64)>,
    discard: bool,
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
            let match_record = || {
                bruhs_models::ids::validate_id(&id).ok()?;
                let mut meetings = library::meetings(&path)
                    .ok()?
                    .into_iter()
                    .filter(|m| m.id == id);
                let meeting = meetings.next()?;
                if meetings.next().is_some() || started.is_some_and(|t| t != meeting.started_at_ms)
                {
                    return None;
                }
                Some(Arc::new(meeting))
            };
            action(Command::Loaded(sequence, match_record()))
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
        let Form::Note(note) = form else {
            return false;
        };
        let dirty = if let Some(original) = &note.expected {
            original.recording_id.is_some()
                && (note.title != original.title
                    || note.body != original.body
                    || note.recording_id != original.recording_id)
        } else {
            self.editing() && (!note.title.is_empty() || !note.body.is_empty())
        };
        let dirty = dirty || filing && (self.editing() || note.recording_id.is_some());
        if dirty {
            self.discard = true;
            cx.focus(KEEP);
        }
        dirty
    }

    pub(super) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if !self.blocked() {
            return None;
        }
        let (heading_text, dismiss, controls) = if self.discard {
            let keep = action(Command::Keep(self.sequence));
            (
                "Discard changes to this note?",
                keep.clone(),
                row([
                    button(KEEP, "Keep editing", keep),
                    appearance::destructive(
                        "note-discard",
                        "Discard",
                        action(Command::Discard(self.sequence)),
                    ),
                ])
                .gap(8),
            )
        } else {
            let cancel = action(Command::Cancel(self.sequence));
            (
                "Checking the saved recording…",
                cancel.clone(),
                button(CANCEL, "Cancel", cancel),
            )
        };
        let width = (bounds.width - 24.).clamp(0., 390.);
        let height = (bounds.height - 24.).clamp(0., 112.);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([
                heading("note-check-title", heading_text).height(30),
                controls.height(34),
            ])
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

impl Sidebar {
    pub(super) fn inspect_note(&mut self, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        a.link.clear(cx);
        if let (Some(Form::Note(note)), Some(path)) = (&a.form, self.dock.library.source.clone()) {
            if let Some(id) = note.recording_id.clone() {
                a.link.load(path, id, None, Purpose::Check, cx);
            }
        }
    }

    pub(super) fn note_link(&mut self, cmd: Command, cx: &mut Context<Action>) {
        let writable = self.local_writable();
        let path = self.dock.library.source.clone();
        let a = &mut self.dock.agenda;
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
                            a.error = Some(STALE);
                            cx.focus("agenda-title");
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
                    Purpose::Check if matches!(&a.form,Some(Form::Note(note)) if note.recording_id.as_ref()==Some(&meeting.id)) =>
                    {
                        link.available = Some((meeting.title.clone(), meeting.started_at_ms));
                    }
                    Purpose::Show if matches!(&a.form,Some(Form::Note(note)) if note.recording_id.as_ref()==Some(&meeting.id)) =>
                    {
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
            Command::Keep(sequence) if link.discard && sequence == link.sequence => {
                link.discard = false;
                cx.focus("agenda-title");
            }
            Command::Discard(sequence) if link.discard && sequence == link.sequence => {
                a.finish_editor(cx)
            }
            Command::Cancel(sequence)
                if !link.discard && link.blocked() && sequence == link.sequence =>
            {
                link.pending = None;
                cx.cancel(READ);
                if a.form.is_some() {
                    cx.focus("agenda-title");
                } else {
                    a.history.restore_focus(cx);
                }
            }
            _ if link.blocked() || a.confirm => {}
            Command::New(row) if writable && a.form.is_none() => {
                let (Some(path), Some((id, started))) = (path, a.history.recording(row)) else {
                    return;
                };
                link.load(path, id.into(), Some(started), Purpose::Create(row), cx);
            }
            Command::Show(editor)
                if a.editor_id == editor && !link.editing() && a.history.summary.is_none() =>
            {
                let (Some(Form::Note(note)), Some(path), Some((_, started))) =
                    (&a.form, path, &link.available)
                else {
                    return;
                };
                if let Some(id) = note.recording_id.clone() {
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
