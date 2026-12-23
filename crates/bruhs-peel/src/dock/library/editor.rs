use super::*;
use bruhs_models::{models::ui::KnowledgeKindFilter as Kind, EpochMs};
use bruhs_os::state_file::SaveError;
use peel::Shortcut;

mod citations;
mod clip;
mod contact;
mod files;
mod history;
mod identity;
mod note;
mod storage;
mod timeline;

pub(super) const TARGETS: Key = "knowledge-targets";

#[derive(Clone)]
pub(crate) enum Command {
    History(history::Field),
    Citations(citations::Field),
    ShowHistory,
    ShowContact,
    ShowTimeline,
    ShowIdentity(u64, bool),
    Identity(identity::Field),
    SaveIdentity(u64, u64),
    Contact(contact::Field),
    Timeline(timeline::Field),
    ShowFiles,
    File(files::Event),
    Delete,
    DeleteSource(u64),
    DocumentTool(u64, note::Tool),
    ConfirmDelete(u64),
    ShowCitations,
    ShowLinks,
    Targets(Result<Vec<bruhs_models::KnowledgeLink>, ()>),
    ReturnToEdit,
    NewNote,
    NewProjectNote(Arc<bruhs_models::KnowledgeLink>),
    NewClip,
    Edit,
    Note(note::Field),
    Clip(clip::Field),
    Save(u64),
    Cancel(u64),
    Discard(u64),
    Resume(u64),
    Saved(Result<Option<Arc<Content>>, &'static str>),
}

impl Command {
    pub(super) fn page(&self) -> Page {
        match self {
            Self::ShowContact | Self::ShowTimeline | Self::ShowIdentity(..) => Page::People,
            _ => Page::Knowledge,
        }
    }
}

pub(super) fn command(event: Command) -> Action {
    edit(Edit::Editor(event))
}

pub(super) fn new_note() -> Action {
    command(Command::NewNote)
}

pub(super) fn new_clip() -> Action {
    command(Command::NewClip)
}

pub(super) fn edit_current() -> Action {
    command(Command::Edit)
}

#[derive(Clone)]
pub(super) enum Original {
    Document(Arc<KnowledgeDocument>),
    Source(Arc<SourceClip>),
}

pub(super) enum Revision {
    Restore(String),
    Attach(Vec<bruhs_models::AttachmentMeta>),
    Links(Vec<bruhs_models::KnowledgeLink>),
    Citations(Vec<bruhs_models::KnowledgeCitation>),
}

pub(super) enum Change {
    Relationship {
        before: Option<Arc<bruhs_models::RelationshipProfile>>,
        next: Box<bruhs_models::RelationshipProfile>,
    },
    Delete {
        original: Original,
        now: i64,
    },
    Revise {
        original: Arc<KnowledgeDocument>,
        revision: Revision,
        now: i64,
    },
    Document {
        original: Option<Arc<KnowledgeDocument>>,
        next: KnowledgeDocument,
    },
    Source {
        original: Option<Arc<SourceClip>>,
        next: SourceClip,
    },
}

enum Form {
    Identity(Box<identity::Panel>),
    Contact(Box<contact::Panel>),
    Timeline(Box<timeline::Panel>),
    Delete(Original),
    Files(files::Panel),
    History(history::Panel),
    LoadingLinks(Arc<KnowledgeDocument>),
    References(citations::Panel),
    Note(note::Form),
    Clip(clip::Form),
}

impl Form {
    fn first(&self) -> Key {
        match self {
            Self::Identity(panel) => panel.first(),
            Self::Contact(_) => contact::FIRST,
            Self::Timeline(_) => timeline::FIRST,
            Self::History(_) => history::FIRST,
            Self::References(_) => citations::FIRST,
            Self::Delete(_) | Self::LoadingLinks(_) => "knowledge-cancel",
            Self::Files(_) => files::ADD,
            Self::Note(_) => note::FIRST,
            Self::Clip(_) => clip::FIRST,
        }
    }

    fn ready(&self) -> bool {
        match self {
            Self::History(panel) => panel.selected().is_some(),
            _ => self.dirty(),
        }
    }
    fn dirty(&self) -> bool {
        match self {
            Self::Files(_) | Self::Delete(_) | Self::History(_) | Self::LoadingLinks(_) => false,
            Self::Identity(panel) => panel.dirty(),
            Self::Contact(panel) => panel.dirty(),
            Self::Timeline(panel) => panel.dirty(),
            Self::References(panel) => panel.dirty(),
            Self::Note(form) => form.dirty(),
            Self::Clip(form) => form.dirty(),
        }
    }
}

enum Destination {
    Profile(String),
    People,
    Directory,
    Record(Kind, String),
}

enum Stage {
    Editing,
    Confirm,
    Saving(Destination),
}

pub(super) struct Editor {
    form: Form,
    creating: bool,
    error: Option<&'static str>,
    stage: Stage,
}

fn save_message(error: SaveError) -> &'static str {
    match error {
        SaveError::Conflict => "Changed on disk. Copy edits before reloading.",
        SaveError::Busy => "Workspace busy. Try saving again.",
        SaveError::Io(_) => "Check storage and verify the file before retrying.",
    }
}

impl Editor {
    fn inline(&self) -> bool {
        cfg!(target_os = "macos")
            && !self.creating
            && matches!(self.form, Form::Clip(_) | Form::Note(_))
    }

    fn open(cmd: Command, library: &mut Library, cx: &mut Context<Action>) -> Option<Self> {
        let id = library.editor_id.wrapping_add(1);
        let creating = matches!(
            cmd,
            Command::NewNote | Command::NewClip | Command::NewProjectNote(_)
        );
        let form = match cmd {
            Command::ShowIdentity(key, merge) => {
                Form::Identity(Box::new(identity::Panel::new(library, id, key, merge)?))
            }
            Command::ShowContact | Command::ShowTimeline => {
                let person = library.people.selected_person()?;
                let before = library.people.relationship(&person.id);
                if matches!(cmd, Command::ShowContact) {
                    Form::Contact(Box::new(contact::Panel::new(person.id.clone(), before, id)))
                } else {
                    Form::Timeline(Box::new(timeline::Panel::new(
                        person.id.clone(),
                        before,
                        id,
                    )))
                }
            }
            Command::Delete | Command::DeleteSource(_) => {
                let original = library.knowledge.current()?;
                if matches!(&original, Original::Document(doc) if !doc.attachments.is_empty() && library.storage.is_none())
                {
                    return None;
                }
                Form::Delete(original)
            }
            Command::ShowFiles => {
                let Original::Document(doc) = library.knowledge.current()? else {
                    return None;
                };
                Form::Files(files::Panel::new(doc, library.storage.clone()?, id))
            }
            Command::ShowLinks => {
                let Original::Document(document) = library.knowledge.current()? else {
                    return None;
                };
                let source = library.source.clone()?;
                let current = document.id.clone();
                cx.latest(TARGETS, move || {
                    command(Command::Targets(
                        storage::link_targets(&source, &current).map_err(|_| ()),
                    ))
                });
                Form::LoadingLinks(document)
            }
            Command::ShowHistory | Command::ShowCitations => {
                let Original::Document(document) = library.knowledge.current()? else {
                    return None;
                };
                if matches!(cmd, Command::ShowHistory) {
                    if document.versions.is_empty() {
                        return None;
                    }
                    Form::History(history::Panel::new(document))
                } else {
                    Form::References(citations::Panel::new(
                        document,
                        library.knowledge.content()?,
                    ))
                }
            }
            Command::NewNote => Form::Note(note::Form::new(None, id)),
            Command::NewProjectNote(project) if library.project.owns(&project) => {
                Form::Note(note::Form::project(project, id))
            }
            Command::NewClip => Form::Clip(clip::Form::new(None, id)),
            Command::Edit => match library.knowledge.current()? {
                Original::Document(d) => Form::Note(note::Form::new(Some(d), id)),
                Original::Source(s) => Form::Clip(clip::Form::new(Some(s), id)),
            },
            _ => return None,
        };
        library.editor_id = id;
        cx.focus(form.first());
        Some(Self {
            form,
            creating,
            error: None,
            stage: Stage::Editing,
        })
    }

    fn save(&mut self, path: &Path, cx: &mut Context<Action>) {
        if !self.creating && !self.form.ready() {
            return;
        }
        let now = EpochMs::now().as_millis();
        let change = match self.form {
            Form::History(ref panel) => {
                let Some(version) = panel.selected() else {
                    return;
                };
                Ok(Change::Revise {
                    original: panel.original().clone(),
                    revision: Revision::Restore(version.to_owned()),
                    now,
                })
            }
            Form::Identity(_) | Form::Delete(_) | Form::Files(_) | Form::LoadingLinks(_) => return,
            Form::References(ref panel) => Ok(Change::Revise {
                original: panel.original().clone(),
                revision: match panel.links() {
                    Some(links) => Revision::Links(links.to_vec()),
                    None => Revision::Citations(panel.citations().to_vec()),
                },
                now,
            }),
            Form::Contact(ref panel) => panel.change(now),
            Form::Timeline(ref panel) => panel.change(now),
            Form::Note(ref form) => form.change(now),
            Form::Clip(ref form) => form.change(now),
        };
        let change = match change {
            Ok(change) => change,
            Err((field, message)) => {
                self.error = Some(message);
                cx.focus(field);
                cx.announce(message);
                return;
            }
        };
        self.submit(path, change, None, cx);
    }

    fn submit(
        &mut self,
        path: &Path,
        change: Change,
        files: Option<Arc<dyn KnowledgeStorage>>,
        cx: &mut Context<Action>,
    ) {
        let target = match &change {
            Change::Relationship { .. } => Destination::People,
            Change::Delete { .. } => Destination::Directory,
            Change::Revise { original, .. } => {
                Destination::Record(Kind::Documents, original.id.clone())
            }
            Change::Document { next, .. } => Destination::Record(Kind::Documents, next.id.clone()),
            Change::Source { next, .. } => Destination::Record(Kind::Sources, next.id.clone()),
        };
        let path = path.to_owned();
        self.write(
            target,
            path,
            move |path| storage::persist(path, change, files.as_deref()).map_err(save_message),
            cx,
        );
    }

    fn write(
        &mut self,
        target: Destination,
        path: PathBuf,
        save: impl FnOnce(&Path) -> Result<(), &'static str> + Send + 'static,
        cx: &mut Context<Action>,
    ) {
        let page = if matches!(target, Destination::People | Destination::Profile(_)) {
            Page::People
        } else {
            Page::Knowledge
        };
        if cx.submit("knowledge-write", move || {
            let result = save(&path).map(|()| load::read(&path, page).ok().map(Arc::new));
            command(Command::Saved(result))
        }) {
            self.stage = Stage::Saving(target);
            cx.focus("knowledge-saving");
        }
    }

    fn contents(&self, width: f64, height: f64, id: u64) -> (View<Action>, Action) {
        let cancel = command(Command::Cancel(id));
        match self.stage {
            Stage::Confirm => {
                let resume = command(Command::Resume(id));
                return (
                    column([
                        heading("knowledge-discard-title", "Discard unsaved changes?"),
                        row([
                            button("knowledge-resume", "Keep editing", resume.clone()),
                            button(
                                "knowledge-discard",
                                "Discard",
                                command(Command::Discard(id)),
                            ),
                        ])
                        .gap(8)
                        .height(34),
                    ])
                    .gap(12),
                    resume,
                );
            }
            Stage::Saving(..) => return (label("knowledge-saving", "Saving…"), cancel),
            Stage::Editing => {}
        }
        let (title, body) = match &self.form {
            Form::Identity(panel) => panel.view(),
            Form::Contact(panel) => ("Contact details", panel.view(width, height)),
            Form::Timeline(panel) => ("Activity", panel.view(width, height)),
            Form::Files(panel) => ("Attachments", panel.view()),
            Form::Delete(original) => {
                let (title, name, message) = match original {
                    Original::Document(doc) => (
                        "Delete document?",
                        &doc.title,
                        "This removes its history and attached files.",
                    ),
                    Original::Source(clip) => (
                        "Delete source?",
                        &clip.title,
                        "This removes citations from current documents.",
                    ),
                };
                (
                    title,
                    column([
                        label("knowledge-delete-name", name.as_str()).height(24),
                        label("knowledge-delete-warning", message)
                            .fill_height()
                            .control_style(peel::ControlStyle {
                                wrap_label: true,
                                text: appearance::theme().body,
                                ..Default::default()
                            }),
                    ])
                    .gap(6)
                    .fill_height(),
                )
            }
            Form::History(panel) => ("Version history", panel.view(width, height)),
            Form::LoadingLinks(_) => (
                "Links",
                label(
                    "knowledge-links-progress",
                    if self.error.is_some() {
                        "Cancel and reopen Links to try again."
                    } else {
                        "Loading records…"
                    },
                )
                .fill_height(),
            ),
            Form::References(panel) => (
                if panel.links().is_some() {
                    "Links"
                } else {
                    "Citations"
                },
                panel.view(width, height),
            ),
            Form::Note(f) => (
                if self.creating {
                    "New document"
                } else {
                    "Edit document"
                },
                f.view(width, height),
            ),
            Form::Clip(f) => (
                if self.creating {
                    "New source"
                } else {
                    "Edit source"
                },
                f.view(width, height),
            ),
        };
        let theme = appearance::theme();
        let title = heading("knowledge-edit-title", title);
        let title = if let Form::Note(note) = &self.form {
            use bruhs_models::logic::knowledge_library::document_copy;
            let status = if self.creating || note.dirty() {
                document_copy::UNSAVED
            } else {
                document_copy::SAVED
            };
            row([
                title,
                label("knowledge-save-line", status)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    })
                    .width(119),
            ])
            .center_items()
        } else {
            title
        };
        let mut views = vec![title.height(26), body];
        if let Some(error) = self.error {
            views.push(label("knowledge-edit-error", error).height(32));
        }
        let confirm = match self.form {
            Form::Delete(_) => Some(appearance::destructive(
                "knowledge-confirm-delete",
                "Delete",
                command(Command::ConfirmDelete(id)),
            )),
            Form::Identity(ref panel) => panel.confirm(),
            Form::Files(_) => None,
            _ => Some(
                button(
                    "knowledge-save",
                    match &self.form {
                        Form::History(_) => "Restore version",
                        Form::Clip(_) if self.creating => "Save clip",
                        Form::Clip(_) => "Save source",
                        _ => "Save",
                    },
                    command(Command::Save(id)),
                )
                .enabled(self.creating || self.form.ready())
                .background(theme.selection)
                .corner_radius(7),
            ),
        };
        let close = if matches!(self.form, Form::Files(_)) {
            "Done"
        } else {
            "Cancel"
        };
        views.push(
            row(std::iter::once(button("knowledge-cancel", close, cancel.clone())).chain(confirm))
                .gap(8)
                .height(34),
        );
        let dismiss = if matches!(&self.form, Form::Note(note) if note.previewing()) {
            command(Command::ReturnToEdit)
        } else {
            cancel
        };
        (column(views).gap(8), dismiss)
    }
}

impl Library {
    pub(super) fn sync_inline(&mut self, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") || !self.writable || self.editing() {
            return;
        }
        let Some((kind, id)) = self
            .knowledge
            .inline_target()
            .filter(|_| matches!(self.status, Status::Ready))
        else {
            self.editor = None;
            return;
        };
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| match &editor.form {
                Form::Clip(form) => kind == Kind::Sources && form.record_id == id,
                Form::Note(form) => kind == Kind::Documents && form.record_id == id,
                _ => false,
            })
        {
            return;
        }
        self.editor = Editor::open(Command::Edit, self, cx);
    }

    pub(super) fn focus_inline(&self, cx: &mut Context<Action>) {
        if let Some(editor) = self.editor.as_ref().filter(|editor| editor.inline()) {
            cx.focus(editor.form.first());
        }
    }

    pub(crate) fn inline_locked(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::inline) && self.editing()
    }

    pub(in crate::dock) fn inline_escape(&self) -> Option<Action> {
        let editor = self
            .editor
            .as_ref()
            .filter(|editor| editor.inline() && matches!(editor.stage, Stage::Editing))?;
        Some(command(
            if matches!(&editor.form,Form::Note(note) if note.previewing()) {
                Command::ReturnToEdit
            } else {
                Command::Cancel(self.editor_id)
            },
        ))
    }

    pub(crate) fn editing(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| {
            !editor.inline() || !matches!(editor.stage, Stage::Editing) || editor.form.dirty()
        })
    }

    pub(crate) fn shortcut(&self, key: Shortcut) -> Option<Action> {
        (key == Shortcut::character('s', false, false)
            && matches!(
                self.editor.as_ref()?,
                Editor {
                    stage: Stage::Editing,
                    form: Form::Clip(_)
                        | Form::Note(_)
                        | Form::References(_)
                        | Form::Contact(_)
                        | Form::Timeline(_),
                    ..
                }
            ))
        .then(|| command(Command::Save(self.editor_id)))
    }

    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let editor = self.editor.as_ref()?;
        if editor.inline() && matches!(editor.stage, Stage::Editing) {
            return None;
        }
        let (w, h) = match editor.stage {
            Stage::Confirm => (380., 116.),
            Stage::Saving(..) => (240., 72.),
            Stage::Editing if matches!(editor.form, Form::Delete(_)) => (428., 232.),
            Stage::Editing => (720., 620.),
        };
        let width = (bounds.width - 20.).clamp(0., w);
        let height = (bounds.height - 20.).clamp(0., h);
        let space = height - 108. - if editor.error.is_some() { 40. } else { 0. };
        let (body, dismiss) = editor.contents((width - 32.).max(0.), space.max(0.), self.editor_id);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: body
                .padding(16)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss,
        })
    }

    pub(super) fn edit(&mut self, cmd: Command, cx: &mut Context<Action>) {
        match cmd {
            Command::Save(id)
            | Command::Discard(id)
            | Command::Cancel(id)
            | Command::ConfirmDelete(id)
            | Command::Resume(id)
                if id != self.editor_id =>
            {
                return
            }
            Command::DocumentTool(id, tool) => {
                if id == self.editor_id
                    && !self.editing()
                    && matches!(self.editor.as_ref().map(|e| &e.form), Some(Form::Note(_)))
                {
                    if let Some(panel) = Editor::open(tool.command(), self, cx) {
                        self.editor = Some(panel);
                    }
                }
                return;
            }
            Command::DeleteSource(id)
                if id != self.editor_id
                    || !matches!(self.editor.as_ref().map(|e| &e.form), Some(Form::Clip(_))) =>
            {
                return
            }
            Command::NewNote
            | Command::NewProjectNote(_)
            | Command::NewClip
            | Command::DeleteSource(_)
                if !self.editing() =>
            {
                self.editor = Editor::open(cmd, self, cx);
                return;
            }
            _ => {}
        }
        let Some(editor) = &mut self.editor else {
            self.editor = Editor::open(cmd, self, cx);
            return;
        };
        match (&editor.stage, cmd) {
            (Stage::Editing, Command::Identity(field)) => {
                if let Form::Identity(panel) = &mut editor.form {
                    editor.error = None;
                    panel.update(field, cx);
                }
            }
            (Stage::Editing, Command::SaveIdentity(id, generation)) if id == self.editor_id => {
                if let (Form::Identity(panel), Some(path)) = (&editor.form, self.source.as_ref()) {
                    if let Some(request) = panel.request(generation) {
                        editor.write(
                            Destination::Profile(request.destination().to_owned()),
                            path.clone(),
                            move |path| request.commit(path),
                            cx,
                        );
                    }
                }
            }
            (Stage::Editing, Command::Contact(field)) => {
                if let Form::Contact(panel) = &mut editor.form {
                    editor.error = None;
                    panel.update(field, cx);
                }
            }
            (Stage::Editing, Command::Timeline(field)) => {
                if let Form::Timeline(panel) = &mut editor.form {
                    editor.error = None;
                    panel.update(field, cx);
                }
            }
            (Stage::Editing, Command::ConfirmDelete(_)) => {
                if let (Form::Delete(original), Some(path)) = (&editor.form, self.source.as_deref())
                {
                    let change = Change::Delete {
                        original: original.clone(),
                        now: EpochMs::now().as_millis(),
                    };
                    editor.submit(path, change, self.storage.clone(), cx);
                }
            }
            (Stage::Editing, Command::File(event)) => {
                if let Some(path) = self.source.as_deref() {
                    editor.file_event(event, path, cx);
                }
            }
            (Stage::Editing, Command::Targets(result)) => {
                if let Form::LoadingLinks(document) = &editor.form {
                    match result {
                        Ok(links) => {
                            editor.form = Form::References(citations::Panel::for_links(
                                document.clone(),
                                links,
                            ));
                            cx.focus(editor.form.first());
                        }
                        Err(()) => editor.error = Some("Could not read workspace records."),
                    }
                }
            }
            (Stage::Editing, Command::History(field)) => {
                if let Form::History(panel) = &mut editor.form {
                    editor.error = None;
                    panel.update(field, cx);
                }
            }
            (Stage::Editing, Command::Citations(field)) => {
                if let Form::References(panel) = &mut editor.form {
                    editor.error = None;
                    panel.update(field, cx);
                }
            }
            (Stage::Editing, Command::ReturnToEdit) => {
                if let Form::Note(note) = &mut editor.form {
                    note.resume(cx);
                }
            }
            (Stage::Editing, Command::Note(field)) => {
                if let Form::Note(form) = &mut editor.form {
                    editor.error = None;
                    form.update(field, cx);
                }
            }
            (Stage::Editing, Command::Clip(field)) => {
                if let Form::Clip(form) = &mut editor.form {
                    editor.error = None;
                    form.update(field, cx);
                }
            }
            (Stage::Editing, Command::Save(_)) => {
                if let Some(path) = self.source.as_deref() {
                    editor.save(path, cx);
                }
            }
            (Stage::Editing, Command::Cancel(_)) if editor.form.dirty() => {
                editor.stage = Stage::Confirm;
                cx.focus("knowledge-resume");
            }
            (Stage::Editing, Command::Cancel(_)) | (Stage::Confirm, Command::Discard(_)) => {
                if editor.inline() {
                    self.editor = None;
                    self.knowledge.update(knowledge::Edit::Back, cx);
                    return;
                }
                if matches!(editor.form, Form::LoadingLinks(_)) {
                    cx.cancel(TARGETS);
                }
                cx.focus(
                    if matches!(
                        editor.form,
                        Form::Contact(_) | Form::Timeline(_) | Form::Identity(_)
                    ) {
                        "people-profile"
                    } else {
                        self.knowledge.focus_after_edit()
                    },
                );
                self.editor = None;
            }
            (Stage::Confirm, Command::Resume(_)) => {
                editor.stage = Stage::Editing;
                cx.focus(editor.form.first());
            }
            (Stage::Saving(..), Command::Saved(Err(message))) => {
                editor.stage = Stage::Editing;
                editor.error = Some(message);
                cx.focus(editor.form.first());
                cx.announce(message);
            }
            (Stage::Saving(target), Command::Saved(Ok(content))) => {
                if let Some(data) = content {
                    match target {
                        Destination::Directory => self.knowledge.load(data, cx),
                        Destination::People => self.people.load(data, cx),
                        Destination::Profile(id) => {
                            self.people.load(data, cx);
                            if !self.people.open_person(id, cx) {
                                self.status = Status::SavedUnreadable;
                                cx.focus("library-reload");
                            }
                        }
                        Destination::Record(kind, id) => {
                            self.knowledge.saved(data, *kind, id.clone(), cx)
                        }
                    }
                } else {
                    self.status = Status::SavedUnreadable;
                    cx.focus("library-reload");
                }
                self.editor = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session};

    #[test]
    fn knowledge_retry_after_an_ambiguous_creation_cannot_duplicate_either_record() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("desktop.json");
        for (button, collection) in [
            ("knowledge-new-document", "knowledge_documents"),
            ("knowledge-new-source", "source_clips"),
        ] {
            let mut ui: Session<Sidebar> = super::super::tests::editable(&path);
            assert!(ui.input(button, Input::Activate));
            if collection == "source_clips" {
                assert!(ui.input("clip-title", Input::Edit("Forecast".into())));
                assert!(ui.input("clip-url", Input::Edit("https://orchard.invalid".into())));
            }
            let form = &ui.model().dock.library.editor.as_ref().unwrap().form;
            let prepare = |now| match form {
                Form::Note(note) => note.change(now).unwrap(),
                Form::Clip(clip) => clip.change(now).unwrap(),
                _ => unreachable!(),
            };
            storage::save(&path, prepare(1)).unwrap();
            let original = std::fs::read(&path).unwrap();
            let _retry = storage::save(&path, prepare(2));
            let bytes = std::fs::read(&path).unwrap();
            let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                data[collection].as_array().unwrap().len(),
                1,
                "retry duplicated {collection}"
            );
            assert_eq!(bytes, original);
        }
    }
}
