//! The right panel belongs to the window. Project reads are scoped to the
//! active root, while the task registry and terminal tabs span projects.
mod branch;
pub mod database;
mod diff;
mod editor;
mod file;
mod folder;
pub(crate) mod lifecycle;
mod links;
pub(crate) mod scripts;
pub(crate) use links::reply_links;
pub(crate) mod preferences;
#[cfg(test)]
mod preferences_tests;
mod preview;
#[cfg(test)]
mod preview_tests;
mod pull;
pub use pull::PullTarget;
mod repositories;
pub use repositories::Repository;
mod review;
mod view;
use super::{appearance, terminal, Action, Sidebar};
pub(crate) use file::Attachment;
pub use file::Image;
use file::OpenFile;
use peel::{Context, Item, Rows, TextBuffer, TextSnapshot, TextStyle};
use std::{future::Future, pin::Pin, sync::Arc};

const READ: &str = "panel-read";
const WATCH: &str = "panel-tasks";

pub enum Read {
    Folder(String),
    File(String),
    Upload(String),
    Diff { hide_whitespace: bool },
}
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub directory: bool,
}
pub enum Page {
    Folder(Vec<Entry>),
    Image(Image),
    Source {
        body: String,
        note: String,
    },
    Diff {
        body: String,
        files: usize,
        truncated: bool,
    },
}
pub struct Task {
    pub id: String,
    pub label: String,
    pub status: String,
    pub running: bool,
    pub log: String,
}
pub struct Snapshot {
    pub version: u64,
    pub tasks: Vec<Task>,
}

/// A local listener offered to the user for explicit navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub port: u16,
    pub command: String,
    pub pid: u32,
}

/// Reads run on a worker. The registry future waits for a change without a timer.
pub trait Backend: Send + Sync + 'static {
    /// Offer project-scoped database browsing through the local owner service.
    fn supports_databases(&self) -> bool {
        false
    }
    /// Execute a database request for an already verified project on a worker.
    fn database(
        &self,
        _project: &str,
        _request: database::Command,
    ) -> Result<database::Reply, String> {
        Err("Databases are unavailable.".into())
    }
    /// Return a small PNG from a trusted local checkout without contacting a remote.
    fn project_icon(&self, _root: &str) -> Option<Vec<u8>> {
        None
    }
    /// Identify a trusted checkout from local Git metadata without contacting a remote.
    fn repository(&self, _root: &str) -> Option<Repository> {
        None
    }
    /// Return ranked project-relative paths. Folder paths end in a slash.
    fn mentions(&self, _root: &str, _query: &str) -> Result<Vec<Entry>, String> {
        Ok(Vec::new())
    }
    /// Find the signed-in user's review for a branch in a trusted checkout.
    /// Only a successful empty result can clear an earlier observation.
    fn branch_pull(
        &self,
        _root: &str,
        _branch: &str,
    ) -> Result<Option<crate::chat::PullRequest>, String> {
        Err("Branch reviews unavailable.".into())
    }
    /// Read metadata for a GitHub review explicitly opened from a reply.
    fn view_pull(&self, _target: &PullTarget) -> Result<crate::chat::PullRequest, String> {
        Err("Pull request details unavailable.".into())
    }
    fn open_mail(&self, _url: &str) -> Result<(), String> {
        Err("No mail application available.".into())
    }
    fn preview_servers(&self) -> Vec<Server> {
        Vec::new()
    }
    fn open_preview(&self, _url: &str) -> Result<(), String> {
        Err("No browser available.".into())
    }
    fn editors(&self) -> Vec<&'static bruhs_models::logic::editor::EditorDefinition> {
        Vec::new()
    }
    /// Open an installed editor on the verified checkout directory.
    fn open_folder(&self, _root: &str, _id: &str) -> Result<&'static str, String> {
        Err("Opening a folder is unavailable.".into())
    }
    /// Whether this host can open the platform's terminal application.
    fn supports_system_terminal(&self) -> bool {
        false
    }
    /// Open a verified checkout directory, or the user's home for a projectless thread.
    fn open_system_terminal(&self, _root: Option<&str>) -> Result<(), String> {
        Err("System Terminal is unavailable.".into())
    }
    fn open_editor(
        &self,
        _root: &str,
        _path: &str,
        _line: Option<u32>,
        _id: &str,
    ) -> Result<&'static str, String> {
        Err("No supported editors found".into())
    }
    fn read(&self, root: &str, request: Read) -> Result<Page, String>;
    fn tasks(&self, after: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>>;
    fn stop(&self, id: &str) -> Result<(), String>;
    fn dismiss(&self, id: &str) -> Result<(), String>;
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tool {
    #[default]
    Launcher,
    Preview,
    Terminal,
    Diff,
    Tasks,
    Files,
    File,
    Pull,
}

#[derive(Clone)]
pub(super) enum Event {
    Resize(peel::DividerEvent),
    Toggle(Option<Tool>),
    Database(database::Edit),
    Preview(preview::Change),
    Link(links::Change),
    Pull(pull::Change),
    BranchReview(Arc<lifecycle::Lookup>),
    Repositories(repositories::Identities),
    ProjectIcons(repositories::Icons),
    CheckPulls,
    PullsChecked(Arc<[lifecycle::Lookup]>),
    CopyPull { link: bool },
    Close,
    Open(Tool),
    Add,
    CancelAdd,
    Remove(Tool),
    Reload,
    Whitespace,
    ToggleWrap,
    Find(review::Find),
    OpenDiff(u64, usize),
    Card(u64, usize, crate::snapshot::CardAction),
    Scopes,
    CancelScope,
    SelectScope(u64),
    Patch(Arc<review::Patch>),
    Filter(bruhs_models::logic::review::DiffReviewFilter),
    FoldAll,
    Review(u64, peel::Key),
    Editor(editor::Command),
    FolderEditor(folder::Command),
    Script(scripts::Command),
    Up,
    Entry(u64),
    Attachment(Arc<Attachment>),
    Loaded(Arc<Result<Page, String>>),
    Changed(Arc<Snapshot>),
    Expand(u64),
    Stop(String),
    Dismiss(String),
    StartChat,
}

struct Drag {
    origin: i32,
    width: u16,
    proposed: Option<f64>,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) preferred_width: Option<f64>,
    drag: Option<Drag>,
    hovered: bool,
    pub service: Option<Arc<dyn Backend>>,
    pub open: bool,
    pub(super) adding: bool,
    active: Tool,
    database: Box<database::Browser>,
    preview: preview::State,
    #[cfg(target_os = "macos")]
    pub(crate) removing_profile: Option<(bruhs_models::Uuid, Option<u64>)>,
    pub(super) external_pulls: bool,
    pub(super) manual_panels: bool,
    branch: branch::State,
    repository_scan: Option<(usize, std::time::Instant)>,
    pub(crate) lifecycle: Option<lifecycle::State>,
    pull: Option<pull::Review>,
    tabs: Vec<Tool>,
    root: Option<usize>,
    checkout: String,
    directory: String,
    file: Option<OpenFile>,
    image: Option<Image>,
    file_match: Option<std::ops::Range<usize>>,
    review: diff::Review,
    changes: review::Changes,
    editor: editor::Editor,
    folder: folder::State,
    pub(crate) scripts: scripts::State,
    pub(super) folder_opener: Option<String>,
    pub(super) editor_id: Option<String>,
    pub(super) viewed: Arc<bruhs_models::logic::review::ViewedBook>,
    pub(super) collapsed: bool,
    hide_whitespace: bool,
    blue_orange: bool,
    split: bool,
    unwrapped: bool,
    busy: bool,
    error: Option<String>,
    entries: Vec<(u64, String, bool)>,
    rows: Rows,
    serial: u64,
    document: Option<TextSnapshot>,
    note: String,
    tasks: Option<Arc<Snapshot>>,
    expanded: Option<String>,
    log: Option<TextBuffer>,
    pub(super) bounds: peel::Rect,
    pub width: u16,
    pub overlay: bool,
}

fn valid_preview_url(raw: &str) -> bool {
    if bruhs_models::local_tools::validate_browser_url(raw).is_err() {
        return false;
    }
    url::Url::parse(raw).is_ok_and(|url| {
        url.host().is_some()
            && url.port() != Some(0)
            && url.username().is_empty()
            && url.password().is_none()
    })
}

#[cfg(target_os = "macos")]
fn preview_surface(session: &peel::WebSession, url: &str, revision: u64) -> peel::View<Action> {
    peel::web_view("preview-page", "Web preview", session, url, revision)
}

#[cfg(not(target_os = "macos"))]
fn preview_surface(_: &peel::WebSession, _: &str, _: u64) -> peel::View<Action> {
    peel::label(
        "preview-browser-hint",
        "Use Open in browser to view this page.",
    )
    .control_style(peel::ControlStyle {
        text: appearance::theme().body,
        ..Default::default()
    })
}

impl Panel {
    #[cfg(test)]
    fn page_options(&self) -> Result<&peel::WebOptions, &'static str> {
        self.preview.options()
    }

    pub(super) fn preview_open(&self) -> bool {
        self.open && self.active == Tool::Preview
    }
    pub fn scopes_visible(&self) -> bool {
        self.review.menu.is_some()
    }
    pub fn available(&self) -> bool {
        self.service.is_some()
    }
    pub fn side_terminal(&self) -> bool {
        self.open && self.active == Tool::Terminal
    }
    pub fn docked(&self) -> u16 {
        if self.overlay {
            0
        } else {
            self.width
        }
    }
    fn resize(&mut self, event: peel::DividerEvent) -> bool {
        use peel::DividerEvent::*;
        if self.docked() == 0 {
            return false;
        }
        match event {
            Hover(inside) => self.hovered = inside,
            Press(x) => {
                self.drag = Some(Drag {
                    origin: x,
                    width: self.width,
                    proposed: None,
                })
            }
            Move(x) => {
                if let Some(drag) = &mut self.drag {
                    let delta = f64::from(x) - f64::from(drag.origin);
                    if delta != 0. || drag.proposed.is_some() {
                        drag.proposed = Some(f64::from(drag.width) - delta);
                    }
                }
            }
            Release => {
                if self.drag.take().is_some_and(|drag| drag.proposed.is_some()) {
                    let width = f64::from(self.width)
                        .max(bruhs_models::logic::layout::RIGHT_PANEL_MIN_WIDTH);
                    if self.preferred_width != Some(width) {
                        self.preferred_width = Some(width);
                        return true;
                    }
                }
            }
            Cancel => {
                self.drag = None;
                self.hovered = false;
            }
        }
        false
    }

    fn can_find(&self, key: peel::Key) -> bool {
        self.open
            && self.active == Tool::Diff
            && key.starts_with("panel-")
            && !self.adding
            && !self.scopes_visible()
            && !self.choosing_editor()
    }

    pub(super) fn find_action(&self, focus: Option<peel::Key>) -> Option<Action> {
        let key = focus?;
        self.can_find(key)
            .then_some(Action::Panel(Event::Find(review::Find::Open(key))))
    }

    pub(super) fn cancel_find(&self, key: peel::Key) -> Option<Action> {
        (self.changes.find.open() && self.can_find(key))
            .then_some(Action::Panel(Event::Find(review::Find::Close)))
    }

    fn clear(&mut self, cx: &mut Context<Action>) {
        if !self.preview_open() {
            self.preview.deactivate(cx);
        }
        self.database.reset(self.service.as_ref(), cx);
        self.editor.clear(cx);
        self.changes.clear(self.open && self.active == Tool::Diff);
        self.review.menu = None;
        self.review.options.clear();
        cx.cancel(READ);
        cx.cancel_local_for(WATCH, 0);
        self.entries.clear();
        self.rows = Rows::default();
        self.document = None;
        self.image = None;
        self.file_match = None;
        self.tasks = None;
        self.log = None;
        self.note.clear();
        self.busy = false;
        self.error = None;
    }

    fn listen(&self, after: Option<u64>, cx: &mut Context<Action>) {
        let changes = self.service.as_ref().expect("live panel").tasks(after);
        cx.local_for(WATCH, 0, async move {
            Action::Panel(Event::Changed(Arc::new(changes.await)))
        });
    }

    fn loaded(&mut self, result: &Result<Page, String>) {
        self.busy = false;
        match result {
            Err(reason) => self.error = Some(reason.clone()),
            Ok(Page::Folder(entries)) => {
                let mut rows = Vec::with_capacity(entries.len());
                for entry in entries {
                    self.serial += 1;
                    self.entries
                        .push((self.serial, entry.path.clone(), entry.directory));
                    let item = Item::new(self.serial, entry.name.as_str());
                    rows.push(if entry.directory {
                        item.trailing("›")
                    } else {
                        item
                    });
                }
                self.rows = Rows::new(rows).expect("fresh entry ids");
                if self.entries.is_empty() {
                    self.note = "This folder is empty.".into();
                }
            }
            Ok(Page::Image(image)) => self.image = Some(image.clone()),
            Ok(Page::Source { body, note }) => {
                self.note = note.clone();
                if let Some((first, last)) = self.file.as_ref().and_then(OpenFile::lines) {
                    self.file_match = source_range(body, first, last);
                    if self.file_match.is_none() {
                        self.note =
                            format!("Lines {first}–{last} are outside this preview. {note}");
                    }
                }
                self.document = Some(code(body));
            }
            Ok(Page::Diff { .. }) => unreachable!("worker prepares diffs"),
        }
    }

    fn show_log(&mut self, previous: Option<&Snapshot>) {
        let Some(id) = &self.expanded else {
            self.log = None;
            return;
        };
        let Some(task) = self
            .tasks
            .as_ref()
            .and_then(|s| s.tasks.iter().find(|t| &t.id == id))
        else {
            self.expanded = None;
            self.log = None;
            return;
        };
        let text = task.output();
        let suffix = previous
            .and_then(|s| s.tasks.iter().find(|t| &t.id == id))
            .and_then(|old| text.strip_prefix(old.output()));
        if let (Some(log), Some(added)) = (&mut self.log, suffix) {
            if !added.is_empty() {
                log.push_styled(added, code_style());
            }
        } else {
            let mut log = TextBuffer::default();
            log.push_styled(text, code_style());
            self.log = Some(log);
        }
    }

    fn changed(&mut self, snapshot: Arc<Snapshot>, cx: &mut Context<Action>) {
        let ids: std::collections::HashMap<_, _> = self
            .entries
            .iter()
            .map(|(id, name, _)| (name.as_str(), *id))
            .collect();
        let mut rows = Vec::with_capacity(snapshot.tasks.len());
        let mut entries = Vec::with_capacity(snapshot.tasks.len());
        for running in [true, false] {
            for t in snapshot.tasks.iter().filter(|t| t.running == running) {
                let id = ids.get(t.id.as_str()).copied().unwrap_or_else(|| {
                    self.serial += 1;
                    self.serial
                });
                rows.push(Item::new(id, t.label.as_str()).detail(t.status.as_str()));
                entries.push((id, t.id.clone(), false));
            }
        }
        self.entries = entries;
        self.rows = Rows::new(rows).expect("unique registry ids");
        self.listen(Some(snapshot.version), cx);
        let previous = self.tasks.replace(snapshot);
        self.show_log(previous.as_deref());
    }
}

impl Task {
    fn output(&self) -> &str {
        if !self.log.is_empty() {
            &self.log
        } else if self.running {
            "No output yet..."
        } else {
            "No output."
        }
    }
}

fn code_style() -> TextStyle {
    let prose = appearance::prose();
    TextStyle {
        font: prose.code,
        size: 12,
        ..prose.body
    }
}

fn code(body: &str) -> TextSnapshot {
    let mut buffer = TextBuffer::default();
    buffer.push_styled(body, code_style());
    buffer.snapshot().start_at_top(true)
}

fn patch_code(
    body: &str,
    columns: &[[Option<usize>; 2]],
    gaps: &[usize],
    headers: Vec<review::Header>,
    colors: view::patch::Colors,
    pairs: &[usize],
) -> (TextSnapshot, review::FileLinks) {
    use peel::Rgb;
    let mut buffer = TextBuffer::default();
    let mut actions = Vec::with_capacity(headers.len());
    let mut headers = headers.into_iter().peekable();
    let style = code_style();
    let theme = appearance::theme();
    let muted = TextStyle {
        foreground: theme.secondary.foreground,
        ..style
    };
    let tint = |ink, wash| {
        let background = appearance::overlay(theme.window, wash, 10);
        let line = TextStyle {
            foreground: Some(ink),
            background: Some(background),
            ..style
        };
        let sign = TextStyle {
            foreground: Some(appearance::overlay(background, ink, 60)),
            ..line
        };
        (sign, line)
    };
    let heading = TextStyle {
        background: Some(appearance::overlay(
            theme.window,
            Rgb::from_hex(appearance::prose().palette.surface[2]),
            40,
        )),
        ..muted
    };
    let context = TextStyle {
        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
        ..style
    };
    let added = tint(colors.added_text, colors.added);
    let removed = tint(colors.removed_text, colors.removed);
    for (i, line) in body.split_inclusive('\n').enumerate() {
        if let Some(header) = headers.next_if(|header| header.line == i) {
            actions.push(header.render(&mut buffer, line, style));
            continue;
        }
        let edit = match columns[i] {
            [None, Some(_)] => Some(added),
            [Some(_), None] => Some(removed),
            _ => None,
        };
        if let Some((sign, text)) = edit {
            let split = line.chars().next().map_or(0, char::len_utf8);
            buffer.push_styled(&line[..split], sign);
            buffer.push_styled(&line[split..], text);
            continue;
        }
        let run = match columns[i] {
            [None, None] if gaps.binary_search(&i).is_ok() => {
                buffer.set_paragraph(Some(peel::Paragraph {
                    line_height: 26,
                    ..Default::default()
                }));
                buffer.push_styled(line, muted);
                buffer.set_paragraph(None);
                continue;
            }
            [None, None] if line.starts_with("@@ edit ") => {
                buffer.set_paragraph(Some(peel::Paragraph {
                    line_height: 22,
                    ..Default::default()
                }));
                buffer.push_styled(line, heading);
                buffer.set_paragraph(None);
                continue;
            }
            [None, None] if line.starts_with("@@") => muted,
            [Some(_), Some(_)] => context,
            _ => style,
        };
        buffer.push_styled(line, run);
    }
    let mut doc = buffer.snapshot().start_at_top(true);
    if columns.iter().any(|pair| *pair != [None, None]) {
        doc = doc.with_paired_lines(muted, columns, gaps, pairs);
    }
    (doc, actions.into())
}

fn source_range(body: &str, first: u32, last: u32) -> Option<std::ops::Range<usize>> {
    if first == 0 || first > last {
        return None;
    }
    let mut lines = body.split_inclusive('\n');
    let mut start = 0;
    for _ in 1..first {
        start += lines.next()?.chars().count();
    }
    let mut end = start;
    for number in first..=last {
        let Some(line) = lines.next() else { break };
        let content = line.trim_end_matches(['\r', '\n']);
        end += if number == last && !content.is_empty() {
            content
        } else {
            line
        }
        .chars()
        .count();
    }
    (start < end).then_some(start..end)
}

impl Sidebar {
    pub(super) fn preview_file(
        &mut self,
        path: &str,
        first: u32,
        last: u32,
        cx: &mut Context<Action>,
    ) {
        self.panel_project_changed(cx);
        self.panel.file = Some(OpenFile::Project(path.into(), Some((first, last))));
        self.show_tool(Tool::File, cx);
    }

    pub(super) fn panel_project_changed(&mut self, cx: &mut Context<Action>) {
        self.refresh_placement(cx);
        self.check_repositories(cx);
        self.check_project_icons(cx);
        self.discard_stale_attachment(cx);
        self.scan_folder_editors(cx);
    }

    fn reconcile_panel_checkout(&mut self, cx: &mut Context<Action>) {
        self.discard_stale_pull(cx);
        self.reset_branch_scope(cx);
        let thread = &self.threads[&self.current];
        let root = thread.project;
        let checkout = match (root, thread.reply.project_path()) {
            (None, _) => "",
            (Some(i), "") => self.projects[i].path.as_str(),
            (Some(_), path) => path,
        };
        let p = &mut self.panel;
        let switched = p.review.thread != Some(thread.key);
        let changed = p.root != root || p.checkout != checkout;
        if switched || changed {
            p.change_folder(cx);
            p.scripts.change_checkout(cx);
            p.review = diff::Review::for_thread(thread.key);
        }
        if !changed {
            if switched && p.open && (p.active == Tool::Diff || p.database.active) {
                self.read_panel(cx);
            }
            return;
        }
        p.changes.clear_folds();
        p.changes.clear(false);
        p.root = root;
        checkout.clone_into(&mut p.checkout);
        p.directory.clear();
        p.file = None;
        p.tabs.retain(|tool| *tool != Tool::File);
        if p.active == Tool::File {
            p.active = Tool::Files;
            if !p.tabs.contains(&Tool::Files) {
                p.tabs.push(Tool::Files);
            }
        }
        if p.open && matches!(p.active, Tool::Files | Tool::Diff) {
            self.read_panel(cx);
        }
    }

    fn read_panel(&mut self, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        p.clear(cx);
        let Some(service) = p.service.clone() else {
            return;
        };
        let request = match p.active {
            Tool::Preview => return p.preview.open(service, cx),
            Tool::Tasks => return p.listen(None, cx),
            Tool::Files => Read::Folder(p.directory.clone()),
            Tool::File => match p.file.as_ref().expect("opened file") {
                OpenFile::Project(path, _) => Read::File(path.clone()),
                OpenFile::Attachment(link) => {
                    let link = link.clone();
                    return self.read_attachment(link, service, cx);
                }
            },
            Tool::Diff => {
                let reply = &self.threads[&self.current].reply;
                if p.read_turn(reply, cx) {
                    return;
                }
                Read::Diff {
                    hide_whitespace: p.hide_whitespace,
                }
            }
            _ => return,
        };
        if p.root.is_none() {
            p.error = Some(
                if p.active == Tool::Diff {
                    "Open a project thread to see its working tree."
                } else {
                    "Open a project to browse files."
                }
                .into(),
            );
            return;
        }
        p.busy = true;
        if p.active != Tool::Diff {
            return self.read_project_file(request, service, cx);
        }
        let path = p.checkout.clone();
        let split = p.split;
        cx.latest(READ, move || {
            let result = service.read(&path, request);
            if let Ok(Page::Diff {
                body,
                files,
                truncated,
            }) = result
            {
                Action::Panel(Event::Patch(Arc::new(review::Patch::working_layout(
                    &path, body, files, truncated, split,
                ))))
            } else {
                Action::Panel(Event::Loaded(Arc::new(result)))
            }
        });
    }

    fn show_tool(&mut self, tool: Tool, cx: &mut Context<Action>) {
        self.panel.prefer_manual_panel();
        self.present_tool(tool, true, cx);
    }

    fn present_tool(&mut self, tool: Tool, focus: bool, cx: &mut Context<Action>) {
        if (tool == Tool::Terminal && !self.terminal.available())
            || (tool == Tool::Pull && self.panel.pull.is_none())
            || (tool == Tool::File && self.panel.file.is_none())
        {
            return;
        }
        if self.panel.side_terminal() {
            self.terminal.open = false;
        }
        let p = &mut self.panel;
        p.adding = false;
        p.open = true;
        p.active = tool;
        if tool != Tool::Launcher && !p.tabs.contains(&tool) {
            p.tabs.push(tool);
        }
        self.read_panel(cx);
        if tool == Tool::Terminal {
            self.terminal.open = false;
            self.prepare_panel(self.panel.bounds);
            self.terminal_event(terminal::Event::Show, cx);
        } else if focus {
            cx.focus(if tool == Tool::Preview {
                "preview-url"
            } else if tool == Tool::Launcher {
                if self.terminal.available() {
                    "panel-terminal"
                } else {
                    "panel-diff"
                }
            } else {
                "panel-close"
            });
        }
    }

    pub(super) fn close_panel(&mut self, cx: &mut Context<Action>) {
        self.panel.prefer_manual_panel();
        self.hide_panel(cx);
        cx.focus("draft");
    }

    fn hide_panel(&mut self, cx: &mut Context<Action>) {
        if self.panel.side_terminal() {
            self.terminal.open = false;
        }
        self.panel.adding = false;
        self.panel.open = false;
        self.panel.clear(cx);
    }

    pub(super) fn panel_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(service) = self.panel.service.clone() else {
            return;
        };
        match event {
            Event::Resize(event) => {
                if self.panel.resize(event) {
                    self.schedule_checkpoint(cx, false);
                }
            }
            Event::Toggle(tool) => {
                if self.panel.open && tool.is_none_or(|t| t == self.panel.active) {
                    self.close_panel(cx);
                } else {
                    self.show_tool(tool.unwrap_or(self.panel.active), cx);
                }
            }
            Event::Add => {
                let first = self
                    .panel
                    .additional_tools(self.terminal.available())
                    .next();
                if let Some(first) = first {
                    self.panel.adding = true;
                    cx.focus(first.key());
                }
            }
            Event::CancelAdd => {
                self.panel.adding = false;
                cx.focus("panel-add");
            }
            Event::Close => self.close_panel(cx),
            Event::Open(tool) => self.show_tool(tool, cx),
            Event::CopyPull { link } => self.copy_pull(link, cx),
            Event::BranchReview(result) => self.active_pull_checked(&result, cx),
            Event::ProjectIcons(results) => self.project_icons_loaded(&results, cx),
            Event::Repositories(results) => self.repositories_loaded(&results, cx),
            Event::CheckPulls => self.check_pulls(cx),
            Event::PullsChecked(results) => self.pulls_checked(&results, cx),
            Event::Pull(change) => self.pull_changed(change, service, cx),
            Event::Link(change) => self.follow_link(change, service, cx),
            Event::Database(event) => self.database_event(event, service, cx),
            Event::Preview(event) => {
                if self.panel.open && self.panel.active == Tool::Preview {
                    self.panel.preview.update(event, service, cx);
                }
            }
            Event::Remove(tool) => {
                self.panel.tabs.retain(|t| *t != tool);
                if tool == Tool::Preview {
                    self.panel.preview.deactivate(cx);
                    self.panel.preview.reset();
                }
                if tool == Tool::Pull {
                    self.panel.forget_pull(cx);
                }
                if tool == Tool::File {
                    self.panel.file = None;
                }
                if self.panel.active == tool {
                    self.show_tool(self.panel.tabs.last().copied().unwrap_or_default(), cx);
                }
            }
            Event::OpenDiff(key, message) => self.open_diff(key, message, cx),
            Event::Card(key, message, action) => {
                if let Some(thread) = self.threads.get_mut(&self.current).filter(|t| t.key == key) {
                    thread.reply.toggle_card(message, action);
                }
            }
            Event::Scopes => self.open_scopes(cx),
            Event::CancelScope => {
                self.panel.review.menu = None;
                cx.focus("panel-scope");
            }
            Event::SelectScope(id) => self.select_scope(id, cx),
            Event::Patch(patch) => self.panel.patch_loaded(patch),
            Event::Filter(filter) => {
                if self.panel.changes.filter != filter {
                    self.panel.editor.clear(cx);
                    self.panel.filter_files(filter);
                }
            }
            Event::Script(command) => self.script_event(command, cx),
            Event::FolderEditor(command) => self.folder_event(command, cx),
            Event::Editor(command) => self.editor_command(command, service, cx),
            Event::Review(id, "open-with") => {
                self.editor_command(editor::Command::OpenWith(id), service, cx)
            }
            Event::Review(id, "open-editor") => {
                self.editor_command(editor::Command::Open(id), service, cx)
            }
            Event::FoldAll => {
                if self.panel.fold_all() {
                    self.schedule_checkpoint(cx, false);
                }
            }
            Event::Review(id, command) => {
                if self.panel.review_file(id, command) {
                    self.schedule_checkpoint(cx, false);
                }
            }
            Event::Attachment(link) => self.open_attachment(link, cx),
            Event::Loaded(result) => self.panel.loaded(&result),
            Event::Changed(tasks) => self.panel.changed(tasks, cx),
            Event::Reload => self.read_panel(cx),
            Event::Find(action) => self.panel.find(action, cx),
            Event::ToggleWrap => self.panel.unwrapped = !self.panel.unwrapped,
            Event::Whitespace => {
                self.panel.hide_whitespace = !self.panel.hide_whitespace;
                self.read_panel(cx);
            }
            Event::Up => {
                if let Some(parent) =
                    bruhs_models::logic::branch_pull::parent_dir(&self.panel.directory)
                {
                    self.panel.directory = parent.to_string();
                    self.read_panel(cx);
                }
            }
            Event::Entry(id) => {
                let Some((_, path, directory)) = self.panel.entries.iter().find(|e| e.0 == id)
                else {
                    return;
                };
                if *directory {
                    self.panel.directory = path.clone();
                    self.read_panel(cx);
                } else {
                    self.panel.file = Some(OpenFile::Project(path.clone(), None));
                    self.show_tool(Tool::File, cx);
                }
            }
            Event::Expand(id) => {
                let Some((_, task, _)) = self.panel.entries.iter().find(|e| e.0 == id) else {
                    return;
                };
                self.panel.expanded =
                    (self.panel.expanded.as_ref() != Some(task)).then(|| task.clone());
                self.panel.show_log(None);
            }
            Event::Stop(id) => self.panel.error = service.stop(&id).err(),
            Event::Dismiss(id) => self.panel.error = service.dismiss(&id).err(),
            Event::StartChat => {
                self.close_panel(cx);
                cx.emit(Action::NewThread {
                    inherit_project: true,
                });
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
