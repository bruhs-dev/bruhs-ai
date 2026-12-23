use super::*;
use bruhs_models::{logic::knowledge_library::Index, models::ui::KnowledgeKindFilter as Kind};
use bruhs_models::{KnowledgeDocument, PersonProfile, SourceClip};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod editor;
mod handoff;
mod project;

pub trait KnowledgeStorage: Send + Sync {
    fn store(&self, path: &Path) -> Result<bruhs_models::AttachmentMeta, &'static str>;
    fn open(&self, id: &str) -> Result<(), &'static str>;
    fn remove(&self, ids: &[String]);
}
mod knowledge;
pub(super) mod load;
pub(super) use load::{follow_ups, meetings};
mod people;
mod related;
pub(super) use people::contact_rows;
pub use people::{PeopleHost, PersonChange};

pub(crate) struct Documents {
    documents: Vec<KnowledgeDocument>,
    sources: Vec<SourceClip>,
    document_index: Index,
    source_index: Index,
}

type Relationships = Arc<std::collections::HashMap<String, Arc<bruhs_models::RelationshipProfile>>>;

pub(crate) enum Content {
    Knowledge(Documents),
    People(
        Vec<Arc<PersonProfile>>,
        Relationships,
        Arc<people::Metadata>,
    ),
}

#[derive(Clone)]
pub(crate) enum Edit {
    Ask,
    NewProjectDocument(Arc<bruhs_models::KnowledgeLink>),
    ProjectDocument(u64),
    ToggleProject,
    Editor(editor::Command),
    Knowledge(knowledge::Edit),
    VisitOriginal(Arc<str>),
    OriginalOpened(Arc<str>, bool),
    People(people::Edit),
    Create(people::create::Command),
    Related(related::Command),
    ReturnInbox(Arc<inbox::local::Origin>),
    Reload,
    Loaded(Result<Arc<Content>, ()>),
}

fn edit(event: Edit) -> Action {
    action(Event::Library(event))
}

#[derive(Default)]
pub(crate) struct Library {
    pub(crate) source: Option<PathBuf>,
    pub(crate) writable: bool,
    pub(crate) meeting_host: Option<Arc<dyn crate::meeting_actions::Host>>,
    pub(crate) speaker_host: Option<Arc<dyn crate::SpeakerHost>>,
    pub(crate) people_host: Option<Arc<dyn PeopleHost>>,
    pub(crate) storage: Option<Arc<dyn KnowledgeStorage>>,
    editor: Option<editor::Editor>,
    editor_id: u64,
    project: project::Projects,
    knowledge: knowledge::State,
    #[cfg(target_os = "macos")]
    last_knowledge: Option<BoardPosition>,
    people: people::State,
    status: Status,
    linked: Option<(Kind, String)>,
    return_person: Option<(Page, String)>,
    return_inbox: Option<Arc<inbox::local::Origin>>,
}

pub(super) struct BoardPosition {
    source: PathBuf,
    query: String,
    filter: Kind,
    pages: [usize; 2],
    selection: Option<(Kind, String)>,
}
impl Library {
    pub(super) fn board_position(&self) -> Option<BoardPosition> {
        let source = self.source.clone()?;
        matches!(self.status, Status::Ready).then(|| self.knowledge.board_position(source))
    }
    pub(super) fn resume_board_position(&mut self, mut mark: BoardPosition) {
        if self.source.as_ref() == Some(&mark.source)
            && matches!(self.status, Status::Reading(None))
        {
            #[cfg(target_os = "macos")]
            {
                self.last_knowledge = None;
            }
            self.linked = mark.selection.take();
            self.knowledge.resume_position(mark);
        }
    }
    pub(crate) fn available(&self) -> bool {
        self.source.is_some()
    }
}

impl Page {
    pub(crate) fn library(self) -> bool {
        matches!(self, Self::Knowledge | Self::People)
    }
}

const READ: Key = "library-read";

#[derive(Clone, Copy)]
pub(crate) enum Creation {
    Document,
    WebClip,
}

impl Creation {
    fn action(self) -> Action {
        match self {
            Self::Document => editor::new_note(),
            Self::WebClip => editor::new_clip(),
        }
    }
}

#[derive(Default)]
enum Status {
    #[default]
    Closed,
    Reading(Option<Creation>),
    Ready,
    Failed,
    SavedUnreadable,
}

impl Library {
    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ);
        cx.cancel(editor::TARGETS);
        cx.cancel(related::READ);
        let next_key = self.people.next_key;
        let next_result = self.knowledge.next;
        let draft = std::mem::take(&mut self.people.draft);
        self.project.clear();
        #[cfg(target_os = "macos")]
        let last_knowledge = if self.knowledge.content().is_some() {
            self.board_position()
        } else {
            self.last_knowledge.take()
        };
        *self = Self {
            source: self.source.take(),
            writable: self.writable,
            storage: self.storage.take(),
            meeting_host: self.meeting_host.take(),
            speaker_host: self.speaker_host.take(),
            people_host: self.people_host.take(),
            editor_id: self.editor_id,
            project: std::mem::take(&mut self.project),
            #[cfg(target_os = "macos")]
            last_knowledge,
            return_person: self.return_person.take(),
            ..Self::default()
        };
        self.people.next_key = next_key;
        self.knowledge.next = next_result;
        self.people.draft = draft;
    }

    fn reveal(&mut self, page: Page, kind: Kind, id: &str, cx: &mut Context<Action>) -> bool {
        match page {
            Page::People => self.people.open_person(id, cx),
            Page::Knowledge => self.knowledge.open_saved(kind, id, cx),
            _ => false,
        }
    }

    fn fetch(&mut self, page: Page, cx: &mut Context<Action>) {
        let Some(path) = self.source.clone() else {
            return;
        };
        self.status = Status::Reading(None);
        cx.latest(READ, move || {
            edit(Edit::Loaded(load::read(&path, page).map(Arc::new)))
        });
    }
}

impl Sidebar {
    pub(in crate::dock) fn show_inbox_profile(
        &mut self,
        origin: Arc<inbox::local::Origin>,
        data: Arc<Content>,
        cx: &mut Context<Action>,
    ) {
        let library = &mut self.dock.library;
        library.leave(cx);
        library.return_person = None;
        library.people.load(data, cx);
        if !library.people.open_person(&origin.person, cx) {
            return;
        }
        library.status = Status::Ready;
        library.return_inbox = Some(origin);
        self.dock.page = Page::People;
        self.compact_detail = true;
    }

    fn profile_origin(&self) -> Option<&Arc<inbox::local::Origin>> {
        let library = &self.dock.library;
        let origin = library.return_inbox.as_ref()?;
        (self.dock.page == Page::People
            && library.people.related.is_none()
            && library.people.selected_person()?.id == origin.person)
            .then_some(origin)
    }

    pub(crate) fn library_cancel(&self) -> Option<Action> {
        if !matches!(self.dock.library.status, Status::Ready) {
            return None;
        }
        match self.dock.page {
            Page::People => self
                .profile_origin()
                .map(|origin| edit(Edit::ReturnInbox(origin.clone())))
                .or_else(|| self.dock.library.people.cancel()),
            Page::Knowledge if self.dock.library.project.expanded => {
                Some(edit(Edit::ToggleProject))
            }
            Page::Knowledge => self
                .dock
                .library
                .inline_escape()
                .or_else(|| self.dock.library.knowledge.cancel()),
            _ => None,
        }
    }

    pub(super) fn open_library_record(
        &mut self,
        page: Page,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        self.open_saved_record(page, Kind::Documents, id, cx)
    }

    pub(super) fn open_saved_record(
        &mut self,
        page: Page,
        kind: Kind,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if !page.library() || !self.dock.library.available() {
            return Err("The saved workspace is unavailable.".into());
        }
        if id.trim().is_empty() || id.chars().any(char::is_control) {
            return Err("The link has no valid record ID.".into());
        }
        if self.dock.open() {
            return Err("Close the current dialog before following this link.".into());
        }
        if self.dock.page == page && matches!(self.dock.library.status, Status::Ready) {
            let library = &mut self.dock.library;
            if !library.reveal(page, kind, id, cx) {
                return Err("The linked record is unavailable.".into());
            }
            library.linked = None;
            library.project.expanded = false;
            library.sync_inline(cx);
            library.focus_inline(cx);
            self.compact_detail = true;
            return Ok(());
        }
        self.open_library(page, cx);
        let library = &mut self.dock.library;
        if !matches!(library.status, Status::Reading(_)) {
            library.fetch(page, cx);
        }
        library.linked = Some((kind, id.to_owned()));
        Ok(())
    }

    pub(crate) fn can_create_knowledge(&self) -> bool {
        let library = &self.dock.library;
        library.available()
            && library.writable
            && !self.dock.open()
            && !(self.dock.page == Page::Knowledge
                && matches!(library.status, Status::Failed | Status::SavedUnreadable))
    }

    pub(crate) fn create_knowledge(&mut self, creation: Creation, cx: &mut Context<Action>) {
        if !self.can_create_knowledge() {
            return;
        }
        self.open_library(Page::Knowledge, cx);
        let library = &mut self.dock.library;
        library.linked = None;
        match &mut library.status {
            Status::Reading(pending) => *pending = Some(creation),
            Status::Ready => cx.emit(creation.action()),
            _ => {}
        }
    }

    pub(crate) fn open_library(&mut self, page: Page, cx: &mut Context<Action>) {
        if !self.dock.library.available() || !page.library() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        if self.dock.page != page {
            let returning = self
                .dock
                .library
                .return_person
                .take()
                .filter(|(origin, _)| *origin == self.dock.page && page == Page::People);
            self.dock.library.leave(cx);
            if let Some((_, person)) = returning {
                self.dock.library.linked = Some((Kind::Documents, person));
            }
            self.dock.page = page;
            self.dock.library.fetch(page, cx);
        } else if let Status::Reading(pending) = &mut self.dock.library.status {
            *pending = None;
        }
        cx.focus("library-chat");
    }

    pub(super) fn library_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        if let Edit::Create(command) = event {
            self.create_contact(command, cx);
            return;
        }
        let page = self.dock.page;
        if !page.library() {
            return;
        }
        if matches!(
            event,
            Edit::Editor(editor::Command::ShowIdentity(..) | editor::Command::SaveIdentity(..))
        ) && !self.local_writable()
        {
            cx.announce("People is read only.");
            return;
        }
        let library = &mut self.dock.library;
        if library.editing()
            && !matches!(event, Edit::Editor(_))
            && !(library.inline_locked()
                && matches!(event, Edit::OriginalOpened(..) | Edit::VisitOriginal(_)))
        {
            return;
        }
        match event {
            Edit::ProjectDocument(key)
                if page == Page::Knowledge && matches!(library.status, Status::Ready) =>
            {
                let Some(id) = library.project.document(key).map(str::to_owned) else {
                    return;
                };
                library.project.expanded = false;
                library.linked = None;
                library.reveal(page, Kind::Documents, &id, cx);
            }
            Edit::NewProjectDocument(link)
                if page == Page::Knowledge
                    && library.writable
                    && matches!(library.status, Status::Ready)
                    && library.project.owns(&link) =>
            {
                library.project.expanded = false;
                library.linked = None;
                library.edit(editor::Command::NewProjectNote(link), cx);
            }
            Edit::ToggleProject
                if page == Page::Knowledge
                    && library.writable
                    && matches!(library.status, Status::Ready) =>
            {
                library.project.expanded = !library.project.expanded;
                cx.focus(if library.project.expanded {
                    "knowledge-project-back"
                } else {
                    "knowledge-project-menu"
                });
            }
            Edit::ReturnInbox(origin) => {
                if self
                    .profile_origin()
                    .is_some_and(|current| Arc::ptr_eq(current, &origin))
                {
                    self.return_to_inbox(origin, cx);
                }
            }
            Edit::Ask if page == Page::Knowledge && matches!(library.status, Status::Ready) => {
                self.ask_knowledge(cx)
            }
            Edit::Editor(cmd)
                if library.writable
                    && (library.editing() || cmd.page() == page)
                    && matches!(library.status, Status::Ready) =>
            {
                library.linked = None;
                library.edit(cmd, cx)
            }
            Edit::Loaded(result) => {
                let Status::Reading(creation) = library.status else {
                    return;
                };
                let Ok(data) = result else {
                    library.status = Status::Failed;
                    cx.focus("library-reload");
                    return;
                };
                library.status = Status::Ready;
                match (page, data.as_ref()) {
                    (Page::People, Content::People(..)) => library.people.load(data, cx),
                    (Page::Knowledge, Content::Knowledge(_)) => {
                        #[cfg(target_os = "macos")]
                        if let Some(mark) = library.last_knowledge.take().filter(|mark| {
                            creation.is_none()
                                && library.linked.is_none()
                                && Some(&mark.source) == library.source.as_ref()
                        }) {
                            library.knowledge.reopen(data, mark, cx);
                            self.refresh_knowledge_project();
                            return;
                        }
                        library.knowledge.load(data, cx)
                    }
                    _ => {
                        library.status = Status::Failed;
                        cx.focus("library-reload");
                        return;
                    }
                }
                if let Some(creation) = creation {
                    if page == Page::Knowledge && self.menu.is_none() && self.can_create_knowledge()
                    {
                        cx.emit(creation.action());
                    }
                } else if let Some((kind, id)) = library.linked.take() {
                    if !library.reveal(page, kind, &id, cx) {
                        library.linked = Some((kind, id));
                        cx.focus("library-reload");
                    }
                }
            }
            Edit::Reload if !matches!(library.status, Status::Reading(_)) => {
                library.fetch(page, cx);
                cx.focus("library-chat");
            }
            Edit::Related(cmd)
                if page == Page::People && matches!(library.status, Status::Ready) =>
            {
                self.related_event(cmd, cx)
            }
            Edit::People(event)
                if page == Page::People && matches!(library.status, Status::Ready) =>
            {
                library.linked = None;
                library.people.update(event, cx)
            }
            Edit::VisitOriginal(url)
                if page == Page::Knowledge && matches!(library.status, Status::Ready) =>
            {
                if let Some(service) = self.panel.service.as_ref() {
                    library.knowledge.visit(url, service, cx);
                }
            }
            Edit::OriginalOpened(url, ok)
                if page == Page::Knowledge && matches!(library.status, Status::Ready) =>
            {
                library.knowledge.opened(&url, ok, cx);
            }
            Edit::Knowledge(event)
                if page == Page::Knowledge && matches!(library.status, Status::Ready) =>
            {
                library.linked = None;
                let refocus =
                    matches!(event,knowledge::Edit::Open(id) if library.knowledge.contains_row(id));
                library.knowledge.update(event, cx);
                if refocus {
                    library.focus_inline(cx);
                }
            }
            _ => {}
        }
        if self.dock.page == Page::Knowledge {
            self.dock.library.sync_inline(cx);
            self.refresh_knowledge_project();
        }
    }

    pub(crate) fn library_sidebar(&self) -> View<Action> {
        let library = &self.dock.library;
        if !matches!(library.status, Status::Ready) {
            return spacer();
        }
        match self.dock.page {
            Page::Knowledge if cfg!(target_os = "macos") => self.knowledge_navigation(),
            Page::Knowledge => library.knowledge.sidebar(),
            Page::People => library.people.sidebar(),
            _ => spacer(),
        }
    }

    pub(crate) fn library_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let library = &self.dock.library;
        let people = self.dock.page == Page::People;
        let with_sidebar = self.visible && !compact;
        let width = bounds.width
            - 32.
            - if with_sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        if !people {
            if let Some(project) = library.project_page() {
                return project;
            }
        }
        if let Some(detail) = self
            .clip_page(bounds, with_sidebar, compact)
            .or_else(|| self.note_page(bounds, with_sidebar, compact))
        {
            return detail;
        }
        if !people
            && cfg!(target_os = "macos")
            && matches!(library.status, Status::Ready)
            && library.writable
            && library.linked.is_none()
            && !library.knowledge.has_detail()
        {
            return self.knowledge_home(compact, with_sidebar, width, bounds.height, None);
        }
        let native_people = people
            && cfg!(target_os = "macos")
            && self.local_writable()
            && matches!(library.status, Status::Ready);
        let return_in_bar = native_people && width >= 720.;
        let mut back_to_conversation = self.profile_origin().map(|origin| {
            button(
                "people-return-inbox",
                "Return to conversation",
                edit(Edit::ReturnInbox(origin.clone())),
            )
            .accessibility("Return to conversation in Inbox")
        });
        let mut title =
            heading("library-title", if people { "People" } else { "Knowledge" }).height(20);
        let mut refresh = button("library-reload", "Refresh", edit(Edit::Reload))
            .enabled(!matches!(library.status, Status::Reading(_)));
        let mut chat = button("library-chat", "Chat", action(Event::Chat));
        let native_title = people && cfg!(target_os = "macos");
        if native_title {
            title = title.control_style(ControlStyle {
                text: peel::TextStyle {
                    size: 16,
                    ..appearance::theme().heading
                },
                ..Default::default()
            });
            refresh = refresh
                .icon(appearance::icon(icons::REFRESH, "").bytes)
                .width(30);
            chat = chat
                .icon(appearance::icon(icons::MESSAGE_SQUARE, "").bytes)
                .width(30);
        } else {
            refresh = refresh.width(72);
            chat = chat.width(48);
        }
        let mut controls = vec![self.dock_back(compact), title];
        if return_in_bar {
            controls.extend(back_to_conversation.take().map(|back| back.width(216)));
        }
        controls.extend([refresh, chat]);
        let mut bar = row(controls)
            .height(if compact { 44 } else { 32 })
            .center_items();
        if native_title {
            bar = bar.gap(4);
        }
        let body = match library.status {
            Status::Ready if people => library.people.view(
                width,
                with_sidebar,
                self.local_writable(),
                library.people_host.is_some() && self.local_writable(),
            ),
            Status::Ready
                if cfg!(target_os = "macos")
                    && library.linked.is_none()
                    && !library.knowledge.has_detail() =>
            {
                library
                    .knowledge
                    .results(width, bounds.height, with_sidebar)
            }
            Status::Ready => library.knowledge.view(
                width,
                with_sidebar,
                knowledge::Access {
                    writable: library.writable,
                    files: library.storage.is_some(),
                    ask: self.can_append_workspace_prompt(),
                    links: self.panel.service.is_some(),
                },
            ),
            Status::SavedUnreadable => label(
                "library-error",
                "Saved, but the workspace could not be reopened. Refresh to check it.",
            ),
            Status::Failed => label(
                "library-error",
                "Couldn’t read the saved workspace. Check the file and refresh.",
            ),
            _ => label("library-loading", "Reading the saved workspace…"),
        };
        if cfg!(target_os = "macos")
            && !people
            && matches!(library.status, Status::Ready)
            && library.linked.is_none()
            && library.writable
            && library.knowledge.has_detail()
            && width >= 660.
        {
            return self.knowledge_home(compact, with_sidebar, width, bounds.height, Some(body));
        }
        let source = label(
            "library-source",
            if !library.writable {
                "Saved workspace (read only)"
            } else {
                "Saved workspace"
            },
        );
        let mut parts = vec![bar];
        if !people && !with_sidebar {
            parts.extend(self.compact_knowledge_navigation());
        }
        if return_in_bar {
            parts.push(spacer().height(8));
        } else if let Some(back) = back_to_conversation {
            parts.push(if native_people {
                back.height(32)
            } else if width >= 500. {
                row([source, back.width(216)]).height(32).center_items()
            } else {
                column([source.height(22), back.height(32)])
                    .gap(2)
                    .height(56)
            });
        } else if !native_people {
            parts.push(source.height(24));
        }
        if matches!(library.status, Status::Ready) && library.linked.is_some() {
            let message = if people {
                "Linked person unavailable. Refresh to retry."
            } else {
                "Linked record unavailable. Refresh to retry."
            };
            parts.push(
                label("library-error", message)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(40),
            );
        }
        parts.push(body);
        let pane = column(parts).padding_xy(16, 6);
        row(with_sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}

#[cfg(test)]
mod tests;
