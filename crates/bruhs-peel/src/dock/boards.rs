use bruhs_models::whiteboard::{BoardDocument, BoardSummary, PortableBoard};
use std::sync::Arc;

#[cfg(target_os = "macos")]
mod agent;
mod commands;
mod destinations;
mod links;
mod render;

/// Local project board storage. All methods run on background workers.
pub trait BoardStorage: Send + Sync {
    /// Load a board without acquiring a writer or opening its assets.
    #[cfg(target_os = "macos")]
    fn agent_board(&self, _project: &str, _id: &str) -> Result<BoardDocument, String> {
        Err("The whiteboard profile is unavailable.".into())
    }
    /// Fingerprint an existing source inside a trusted project for a proposed edit.
    #[cfg(target_os = "macos")]
    fn agent_source(&self, _project: &str, _path: &str) -> Result<String, String> {
        Err("The whiteboard source is unavailable.".into())
    }
    fn png(&self, _data: &PortableBoard) -> Result<Vec<u8>, String> {
        Err("PNG export is unavailable.".into())
    }
    fn check_sources(
        &self,
        _project: &str,
        _sources: Vec<board::Source>,
    ) -> Result<Vec<board::Source>, String> {
        Err("Source checks are unavailable.".into())
    }
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String>;
    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String>;
    fn create(&self, project: &str, board: PortableBoard) -> Result<OpenedBoard, String>;
}

/// A validated snapshot and the optional exclusive writer for that file.
#[derive(Clone)]
pub struct OpenedBoard {
    pub data: Arc<PortableBoard>,
    pub writer: Option<Arc<dyn BoardSave>>,
}

/// Keep the underlying file lease until this object and pending work are dropped.
pub trait BoardSave: Send + Sync {
    fn put_asset(&self, asset: &board::Asset, payload: &board::AssetPayload) -> Result<(), String>;
    fn save(&self, document: Arc<BoardDocument>) -> Result<(), String>;
}
use super::{action, Action, Context, Event, Key, Page, Sidebar};
use board::{BoardAction as Op, BoardCommand as Tool, BoardTool};
use bruhs_models::whiteboard as board;
use peel::{Dialog, DrawEvent, Item, Rect, Rows, Shortcut, ShortcutKey, View};
use std::path::PathBuf;
mod folders;
mod jobs;
mod shell;
#[cfg(test)]
mod tests;
mod update;
use std::collections::BTreeMap;

mod controls;
mod files;
mod preview;
mod prompt;

const SURFACE: Key = "board-surface";

#[derive(Clone)]
pub(crate) struct Edit(Command);

#[derive(Clone)]
enum Command {
    #[cfg(target_os = "macos")]
    Agent(agent::Change),
    New,
    Refresh,
    Open(u64),
    Back,
    Tools,
    Files,
    Library,
    Index,
    Folder(folders::Change),
    Links,
    Selection(Arc<controls::Selection>, Op),
    Recover {
        fault: Arc<str>,
        revision: u64,
        op: Op,
    },
    Follow(board::BoardLink),
    WebOpened(bool),
    Run(board::BoardCommand),
    Draw(peel::DrawEvent),
    Prompt(prompt::Change),
    Finished(Result<Arc<jobs::ResultData>, String>),
    Saved(u64, Result<(), String>),
    Selected(jobs::Pick, Result<Vec<PathBuf>, String>),
}

fn edit(cmd: Command) -> Action {
    action(Event::Boards(Edit(cmd)))
}

#[derive(Default)]
pub(crate) struct Boards {
    #[cfg(target_os = "macos")]
    agent: Box<agent::State>,
    pub(crate) title_inset: u16,
    pub(crate) storage: Option<Arc<dyn BoardStorage>>,
    show_toggle: bool,
    show_rail: bool,
    project: String,
    folders: folders::Folders,
    library: Option<Box<super::library::BoardPosition>>,
    rows: Rows,
    ids: BTreeMap<u64, String>,
    next: u64,
    busy: bool,
    blocked: bool,
    notice: String,
    seat: Option<Seat>,
    prompt: Option<prompt::Prompt>,
    inline_files: bool,
    pending_import: Option<PortableBoard>,
    fault: Option<Arc<str>>,
}
struct PointerLayout {
    selected: bool,
    anchor: Option<board::Point>,
    height: f64,
}

struct Seat {
    pointer: Option<PointerLayout>,
    input: board::BoardInput,
    writer: Option<Arc<dyn BoardSave>>,
    saved: u64,
    saving: bool,
    images: BTreeMap<String, Arc<[u8]>>,
    payloads: BTreeMap<String, board::AssetPayload>,
    projection: render::Projection,
    drawing: Option<peel::Drawing>,
    size: (f64, f64),
}

fn now() -> i64 {
    bruhs_models::EpochMs::now().as_millis()
}

impl Boards {
    pub(crate) fn editing(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.agent.review.is_some() {
            return true;
        }
        self.prompt.is_some()
    }
    fn file_panel(&self) -> Option<&prompt::Prompt> {
        self.prompt
            .as_ref()
            .filter(|p| !self.blocked && self.inline_files && p.is_files())
    }
    pub(crate) fn cancel_files(&self) -> Option<Action> {
        self.file_panel()
            .map(|_| edit(Command::Prompt(prompt::Change::Cancel)))
    }
    pub(super) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        #[cfg(target_os = "macos")]
        if let Some(review) = &self.agent.review {
            return Some(review.dialog(self, bounds));
        }
        if self.file_panel().is_some() {
            return None;
        }
        let p = self.prompt.as_ref()?;
        let area = if p.in_panel() {
            shell::panel_bounds(bounds, self.show_rail)
        } else {
            bounds
        };
        Some(p.view(area))
    }
    pub(crate) fn shortcut(&self, key: Shortcut) -> Option<Action> {
        (key.primary && !key.shift && !key.alt && key.key == ShortcutKey::Enter)
            .then(|| edit(Command::Prompt(prompt::Change::Submit)))
    }
    pub(crate) fn view(&self, bounds: Rect) -> View<Action> {
        controls::view(self, bounds)
    }
    pub(crate) fn prepare(&mut self, bounds: Rect) {
        if self.blocked {
            return;
        }
        let size = controls::size(self, bounds);
        self.inline_files =
            cfg!(target_os = "macos") && self.seat.is_some() && size.0 >= 300. && size.1 >= 168.;
        let Some(seat) = self.seat.as_mut() else {
            return;
        };
        if seat.drawing.is_some() && seat.size == size {
            return;
        }
        if seat.size == (0., 0.)
            && size.0 > 0.
            && size.1 > 0.
            && !seat.input.editor.document().shapes.is_empty()
        {
            if let Err(err) = seat.input.fit(size.0, size.1) {
                self.notice = err.to_string();
            }
        }
        seat.size = size;
        seat.drawing = Some(
            seat.projection
                .drawing(&seat.input, &seat.images, size.0, size.1),
        );
    }

    fn show(&mut self, p: prompt::Prompt, cx: &mut Context<Action>) {
        cx.focus(p.focus());
        self.prompt = Some(p);
    }

    fn focus(&self, cx: &mut Context<Action>) {
        cx.focus(if let Some(p) = &self.prompt {
            p.focus()
        } else if self.seat.is_some() {
            SURFACE
        } else if self.project.is_empty() && self.can_choose() {
            folders::CHOOSE
        } else if self.project.is_empty() || self.storage.is_none() {
            "board-chat"
        } else if self.rows.items().is_empty() {
            "board-new"
        } else {
            "board-list"
        });
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        self.cancel_choice(cx);
        #[cfg(target_os = "macos")]
        {
            self.agent.review.take();
            self.agent.defer_review = false;
        }
        self.library = None;
        if let Some(seat) = &mut self.seat {
            seat.input.cancel();
            seat.drawing = None;
        }
        self.prompt = None;
        self.pending_import = None;
    }

    fn can_replace(&self) -> bool {
        self.seat
            .as_ref()
            .is_none_or(|s| !s.saving && s.input.editor.document().revision == s.saved)
    }
}

impl Sidebar {
    fn boards_destination(&self) -> &str {
        if cfg!(target_os = "macos") {
            if self.dock.page == Page::Knowledge {
                if let Some(folder) = self.dock.board.knowledge_checkout() {
                    return if self.projects.iter().any(|p| p.path == folder) {
                        folder
                    } else {
                        ""
                    };
                }
            } else if self.dock.page == Page::Boards && self.dock.boards.library.is_some() {
                return if self.dock.boards.blocked {
                    ""
                } else {
                    &self.dock.boards.project
                };
            }
        }
        self.board_folder()
    }

    pub(crate) fn new_board_project(&self) -> Option<&str> {
        let boards = &self.dock.boards;
        let project = self.boards_destination();
        (boards.storage.is_some()
            && !self.dock.open()
            && !boards.busy
            && boards.can_replace()
            && !project.trim().is_empty())
        .then_some(project)
    }

    pub(crate) fn open_boards(&mut self, cx: &mut Context<Action>) {
        self.show_boards(false, cx);
    }

    pub(crate) fn show_boards(&mut self, create: bool, cx: &mut Context<Action>) {
        if self.dock.boards.storage.is_none() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        let project = self.boards_destination().to_owned();
        self.dock.page = Page::Boards;
        let boards = &mut self.dock.boards;
        boards.blocked = boards.project != project && (boards.busy || !boards.can_replace());
        if boards.blocked {
            cx.focus("board-chat");
            return;
        }
        if boards.busy {
            cx.focus("board-chat");
            return;
        }
        boards.present(project, create, cx);
    }

    pub(super) fn board_event(&mut self, Edit(command): Edit, cx: &mut Context<Action>) {
        let visible = self.dock.page == Page::Boards && !self.dock.boards.blocked;
        if matches!(command, Command::Recover { .. }) && self.dock.open() {
            return;
        }
        let focus = visible && (!self.dock.open() || self.dock.boards.editing());
        #[cfg(target_os = "macos")]
        if let Command::Agent(event) = command {
            self.board_agent_event(event, visible && !self.dock.overlay_open(), cx);
            return;
        }
        #[cfg(target_os = "macos")]
        if self.dock.boards.agent.review.is_some()
            && !matches!(
                command,
                Command::Finished(_) | Command::Saved(..) | Command::Selected(..)
            )
        {
            return;
        }
        if visible
            && !self.dock.overlay_open()
            && self.dock.boards.file_panel().is_some()
            && !matches!(
                command,
                Command::Prompt(_)
                    | Command::Folder(_)
                    | Command::Saved(..)
                    | Command::Finished(_)
                    | Command::Selected(..)
                    | Command::WebOpened(_)
                    | Command::Follow(_)
            )
        {
            self.dock.boards.prompt = None;
            if matches!(command, Command::Files | Command::Draw(_)) {
                self.dock.boards.focus(cx);
                return;
            }
        }
        if matches!(command, Command::Index) {
            if self.dock.page == Page::Knowledge
                && !self.dock.open()
                && self.dock.boards.storage.is_some()
            {
                let position = self.dock.library.board_position();
                self.open_boards(cx);
                self.dock.boards.library = position.map(Box::new);
            }
            return;
        }
        if matches!(command, Command::Library) {
            if self.dock.page == Page::Boards && !self.dock.open() && !self.dock.boards.busy {
                self.open_library(Page::Knowledge, cx);
                if let Some(mark) = self.dock.boards.library.take() {
                    self.dock.library.resume_board_position(*mark);
                }
            }
            return;
        }
        if let Command::Folder(change) = command {
            self.board_folder_event(change, focus, cx);
            return;
        }
        let boards = &mut self.dock.boards;
        match command {
            Command::WebOpened(success) => {
                if !success && visible {
                    boards.notice = "Could not open the linked page.".into();
                }
            }
            Command::Follow(link) if visible && !boards.busy && !boards.editing() => {
                if !boards
                    .seat
                    .as_ref()
                    .is_some_and(|s| links::selected(&s.input).contains(&link))
                {
                    return;
                }
                let result = match &link {
                    board::BoardLink::Person { id } => {
                        self.open_library_record(Page::People, id, cx)
                    }
                    board::BoardLink::Document { id } => {
                        self.open_library_record(Page::Knowledge, id, cx)
                    }
                    board::BoardLink::Meeting { id } => self.open_meeting_record(id, cx),
                    board::BoardLink::Task { id } => self.open_task_record(id, cx),
                    _ => destinations::open(self, &link, cx),
                };
                if let Err(e) = result {
                    self.dock.boards.notice = e;
                    self.dock.boards.focus(cx);
                }
            }
            Command::Finished(result) => boards.finished(result, focus, cx),
            Command::Saved(version, result) => boards.saved(version, result, cx),
            Command::Selected(pick, paths) => boards.selected(pick, paths, visible, cx),
            command if visible && !boards.busy => boards.update(command, cx),
            _ => {}
        }
    }
}
