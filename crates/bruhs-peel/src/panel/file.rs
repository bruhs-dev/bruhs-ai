#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod database_tests;
#[cfg(test)]
mod folder_tests;
#[cfg(target_os = "macos")]
mod reader;
#[cfg(test)]
mod script_tests;
#[cfg(test)]
mod tests;
use super::{Action, Backend, Context, Event, Page, Panel, Read, Sidebar, Tool, READ};
use crate::chat::{WorkspaceTrustHost, WorktreeHost};
use bruhs_models::logic::attachments::{upload_label, UploadedFile};
use std::{
    path::{Component, Path},
    sync::Arc,
};

pub(crate) struct Attachment {
    thread: u64,
    root: String,
    origin: Origin,
    file: UploadedFile,
}

enum Origin {
    Sent {
        message: usize,
        at: usize,
    },
    #[cfg(target_os = "macos")]
    Draft(peel::ButtonBinding),
}

pub(super) enum OpenFile {
    Project(String, Option<(u32, u32)>),
    Attachment(Arc<Attachment>),
}

impl OpenFile {
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Project(path, _) => path,
            Self::Attachment(link) => &link.file.name,
        }
    }

    pub(super) fn lines(&self) -> Option<(u32, u32)> {
        match self {
            Self::Project(_, lines) => *lines,
            Self::Attachment(_) => None,
        }
    }
}

impl Attachment {
    pub(crate) fn sent(
        thread: u64,
        root: String,
        message: usize,
        at: usize,
        file: UploadedFile,
    ) -> Self {
        Self {
            thread,
            root,
            origin: Origin::Sent { message, at },
            file,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn draft(
        thread: &crate::Thread,
        binding: &peel::ButtonBinding,
        file: &UploadedFile,
    ) -> Self {
        Self {
            thread: thread.key,
            root: thread.reply.project_path().to_owned(),
            origin: Origin::Draft(binding.clone()),
            file: file.clone(),
        }
    }

    fn current(&self, sidebar: &Sidebar) -> bool {
        let thread = &sidebar.threads[&sidebar.current];
        thread.key == self.thread
            && thread.reply.project_path() == self.root
            && match &self.origin {
                Origin::Sent { message, at } => {
                    thread.reply.attachment(*message, *at) == Some(&self.file)
                }
                #[cfg(target_os = "macos")]
                Origin::Draft(binding) => {
                    sidebar.panel.available()
                        && sidebar
                            .live
                            .as_ref()
                            .is_some_and(|live| live.store.is_some())
                        && thread.files.ready_copy(binding) == Some(&self.file)
                }
            }
    }
}

pub(super) struct Checkout {
    project: String,
    root: String,
    trust: Option<Arc<dyn WorkspaceTrustHost>>,
    worktrees: Option<Arc<dyn WorktreeHost>>,
}

impl Checkout {
    pub(super) fn project(path: &str, trust: Option<Arc<dyn WorkspaceTrustHost>>) -> Self {
        Self {
            project: path.into(),
            root: path.into(),
            trust,
            worktrees: None,
        }
    }

    pub(super) fn file_root(&self) -> Result<&str, String> {
        if self.root == self.project {
            return Ok(&self.root);
        }
        self.trusted_root()
    }

    pub(super) fn trusted_root(&self) -> Result<&str, String> {
        if !Path::new(&self.root).is_absolute()
            || !Path::new(&self.project).is_absolute()
            || !local_path(&self.root)
            || !local_path(&self.project)
        {
            return Err("Invalid project file path.".into());
        }
        let trust = self
            .trust
            .as_ref()
            .ok_or("Workspace trust is unavailable.")?;
        let trusted = |path: &str| {
            let status = trust.inspect(Path::new(path));
            status.trusted && status.path == path
        };
        if !trusted(&self.project) {
            return Err("Trust the project folder to open its files.".into());
        }
        if self.project != self.root {
            if !trusted(&self.root) {
                return Err("Trust the worktree folder to open its files.".into());
            }
            self.worktrees
                .as_ref()
                .ok_or("Cannot verify this worktree.")?
                .reuse(Path::new(&self.project), Path::new(&self.root))?;
        }
        Ok(&self.root)
    }
}

impl Sidebar {
    pub(super) fn files_and_data(&self) -> peel::View<Action> {
        use super::{api, database};
        use peel::{button, column, row};
        let p = &self.panel;
        let Some(service) = p
            .service
            .as_ref()
            .filter(|s| p.root.is_some() && (s.supports_api() || s.supports_databases()))
        else {
            return p.project();
        };
        let mode = |key, title, action, on| {
            let control = button(key, title, action);
            if on {
                control
                    .background(crate::appearance::theme().selection)
                    .corner_radius(7)
            } else {
                control
            }
        };
        let back = if p.api.active {
            api::edit(api::Edit::Files)
        } else {
            database::edit(database::Edit::Files)
        };
        let mut modes = vec![mode(
            "files-mode",
            "Files",
            back,
            !p.database.active && !p.api.active,
        )];
        if service.supports_databases() {
            modes.push(mode(
                "databases-mode",
                "Databases",
                database::edit(database::Edit::Open),
                p.database.active,
            ));
        }
        if service.supports_api() {
            modes.push(mode(
                "api-mode",
                "API",
                api::edit(api::Edit::Open),
                p.api.active,
            ));
        }
        column([
            row(modes).gap(6).padding_xy(10, 6).height(44),
            if p.api.active {
                p.api.view(self.project_data_writable(), p.width)
            } else if p.database.active {
                p.database.browser(self.project_data_writable())
            } else {
                p.project()
            },
        ])
        .gap(0)
    }

    pub(super) fn open_attachment(&mut self, link: Arc<Attachment>, cx: &mut Context<Action>) {
        if self.live.is_none()
            || self.dock.page != crate::dock::Page::Chat
            || self.dock.open()
            || self.prompts.is_open()
            || !link.current(self)
            || (matches!(link.origin, Origin::Sent { .. }) && !self.threads[&self.current].reply.actions().iter().any(|a| {
                matches!(&a.action, Action::Panel(Event::Attachment(current)) if Arc::ptr_eq(current, &link))
            }))
        {
            return;
        }
        self.panel.select_file(Some(OpenFile::Attachment(link)));
        self.show_tool(Tool::File, cx);
    }

    pub(crate) fn discard_stale_attachment(&mut self, cx: &mut Context<Action>) {
        if matches!(&self.panel.file, Some(OpenFile::Attachment(link)) if !link.current(self)) {
            self.panel.select_file(None);
            self.panel.tabs.retain(|tool| *tool != Tool::File);
            if self.panel.active == Tool::File {
                self.close_panel(cx);
                self.panel.active = Tool::Launcher;
            }
        }
        self.reconcile_panel_checkout(cx);
    }

    pub(super) fn file_checkout(&self) -> Result<Checkout, String> {
        let checkout = self.thread_checkout(&self.current)?;
        if checkout.root != self.panel.checkout {
            return Err("The project checkout changed or is unavailable.".into());
        }
        Ok(checkout)
    }

    pub(super) fn thread_checkout(&self, id: &str) -> Result<Checkout, String> {
        let thread = self
            .threads
            .get(id)
            .ok_or("The thread is no longer available.")?;
        let project = thread
            .project
            .and_then(|i| self.projects.get(i))
            .ok_or("Open a project thread to open this file.")?;
        let root = thread.reply.project_path();
        let matches_checkout = match thread.reply.place().worktree.as_deref() {
            Some(worktree) => root == worktree && root != project.path,
            None => root == project.path,
        };
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.missing_project(thread))
            || thread.reply.settings_path() != project.path
            || !matches_checkout
        {
            return Err("The project checkout changed or is unavailable.".into());
        }
        Ok(Checkout {
            project: project.path.clone(),
            root: root.to_owned(),
            trust: self.trust.host.clone(),
            worktrees: self.live.as_ref().and_then(|live| live.places.host.clone()),
        })
    }

    pub(super) fn read_project_file(
        &self,
        request: Read,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        let checkout = self.file_checkout();
        cx.latest(READ, move || {
            let result = checkout.and_then(|checkout| service.read(checkout.file_root()?, request));
            Action::Panel(Event::Loaded(Arc::new(result)))
        });
    }

    pub(super) fn read_attachment(
        &mut self,
        link: Arc<Attachment>,
        service: Arc<dyn Backend>,
        cx: &mut Context<Action>,
    ) {
        let Some(live) = self.live.as_ref().filter(|_| link.current(self)) else {
            self.panel.error = Some("That attachment is no longer available.".into());
            return;
        };
        let checkout = self.file_checkout();
        let store = live.store.clone();
        self.panel.busy = true;
        cx.latest(READ, move || {
            let result = link.read(service.as_ref(), store.as_ref(), checkout);
            Action::Panel(Event::Loaded(Arc::new(result)))
        });
    }
}

impl Attachment {
    fn read(
        &self,
        service: &dyn Backend,
        store: Option<&crate::chat::FileStore>,
        checkout: Result<Checkout, String>,
    ) -> Result<Page, String> {
        let file = &self.file;
        if !local_path(&file.path) || upload_label(&file.name) != file.name {
            return Err("Invalid attachment path.".into());
        }
        let path = Path::new(&file.path);
        if path.is_absolute() && store.is_some_and(|store| store.accepts(file)) {
            return service.read("", Read::Upload(file.path.clone()));
        }
        #[cfg(target_os = "macos")]
        if matches!(self.origin, Origin::Draft(_)) {
            return Err("This file is missing or outside Bruhs storage.".into());
        }
        let checkout = checkout?;
        let root = Path::new(&self.root);
        let relative = if path.is_absolute() {
            path.strip_prefix(root)
                .map_err(|_| "This file is outside the current checkout.")?
        } else {
            path
        };
        if !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err("Invalid project file path.".into());
        }
        service.read(
            checkout.trusted_root()?,
            Read::File(relative.to_str().ok_or("Invalid file name.")?.into()),
        )
    }
}

fn local_path(raw: &str) -> bool {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.chars().any(char::is_control)
        || raw.starts_with("//")
    {
        return false;
    }
    Path::new(raw)
        .components()
        .all(|component| match component {
            Component::ParentDir => false,
            Component::Prefix(prefix) => matches!(
                prefix.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
            ),
            Component::Normal(name) => !name.to_string_lossy().contains([':', '\\']),
            _ => true,
        })
}

#[derive(Clone)]
pub struct Image {
    pub bytes: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

impl Image {
    pub(super) fn view(&self, panel: &Panel) -> peel::View<Action> {
        use bruhs_models::num::ToIntSaturating;
        let inset = if cfg!(target_os = "macos") { 1 } else { 17 };
        let available = f64::from(panel.width.saturating_sub(inset).max(1));
        let scale = (available / f64::from(self.width))
            .min((panel.bounds.height - 112.).max(1.) / f64::from(self.height));
        #[cfg(not(target_os = "macos"))]
        let scale = scale.min(1.);
        let width = (f64::from(self.width) * scale).max(1.);
        let height = (f64::from(self.height) * scale).max(1.);
        let peel::Rgb(r, g, b) = crate::appearance::theme().window;
        peel::drawing(
            "panel-image",
            panel.file.as_ref().map_or("Image", OpenFile::label),
            peel::Drawing {
                background: [r, g, b, 255],
                items: Arc::from([peel::DrawItem::Image {
                    bounds: peel::Rect {
                        x: (available - width) / 2.,
                        y: 0.,
                        width,
                        height,
                    },
                    rotation: 0.,
                    bytes: self.bytes.clone(),
                }]),
            },
            |_| None,
        )
        .height(height.ceil().to_u16_saturating())
    }
}

pub(super) fn data_rows(rows: peel::Rows) -> peel::Rows {
    use peel::{column, label, row, ControlStyle};
    rows.with_tooltips().with_cells(60, |i, t| {
        let text = |key, s: &str, style| {
            label(key, s).control_style(ControlStyle {
                text: style,
                ..Default::default()
            })
        };
        column([
            row([
                text("project-data-row-name", &i.label, t.body),
                text(
                    "project-data-row-state",
                    i.trailing.as_deref().unwrap_or_default(),
                    t.secondary,
                )
                .width(74),
            ])
            .height(20),
            text(
                "project-data-row-detail",
                i.detail.as_deref().unwrap_or_default(),
                t.secondary,
            )
            .height(20),
        ])
        .gap(4)
        .padding_xy(10, 8)
    })
}

impl Panel {
    pub(super) fn select_file(&mut self, file: Option<OpenFile>) {
        #[cfg(target_os = "macos")]
        {
            self.reading = None;
        }
        self.file = file;
    }

    pub(super) fn folder_rows(&mut self, entries: &[super::Entry]) {
        use crate::{appearance, icons};
        use std::sync::LazyLock;
        static FOLDER: LazyLock<peel::SvgIcon> =
            LazyLock::new(|| appearance::icon(icons::FOLDER, ""));
        static FILE: LazyLock<peel::SvgIcon> = LazyLock::new(|| appearance::icon(icons::FILE, ""));
        let items = entries.iter().map(|entry| {
            self.serial += 1;
            self.entries
                .push((self.serial, entry.path.clone(), entry.directory));
            let item = peel::Item::new(self.serial, entry.name.as_str());
            if cfg!(target_os = "macos") {
                let (icon, kind) = if entry.directory {
                    (&*FOLDER, "Folder")
                } else {
                    (&*FILE, "File")
                };
                item.detail_icons(icon, None)
                    .trailing(kind)
                    .tooltip(entry.name.as_str())
            } else if entry.directory {
                item.trailing("›")
            } else {
                item
            }
        });
        let rows = peel::Rows::new(items).expect("fresh entry ids");
        self.rows = if cfg!(target_os = "macos") {
            rows.with_tooltips().with_cells(32, file_cell)
        } else {
            rows
        };
    }
}

fn file_cell(item: &peel::Item, theme: peel::Theme) -> peel::View<()> {
    use peel::{label, row, ControlStyle, TextStyle};
    row([
        label("project-entry-icon", "")
            .control_style(ControlStyle {
                text: theme.secondary,
                svg: item.detail_icon.map(|icon| icon.bytes),
                svg_size: Some(14),
                ..Default::default()
            })
            .width(14)
            .height(14),
        label("project-entry-name", item.label.as_ref()).control_style(ControlStyle {
            text: TextStyle {
                size: 12,
                ..theme.body
            },
            truncate_tail: true,
            ..Default::default()
        }),
    ])
    .padding_xy(6, 0)
    .gap(8)
    .center_items()
}

pub(super) fn source_extent(
    body: &str,
    first: u32,
    last: u32,
) -> (Option<std::ops::Range<usize>>, Option<u32>) {
    if first == 0 || first > last {
        return (None, Some(first));
    }
    let mut lines = body.split_inclusive('\n');
    let mut start = 0;
    for _ in 1..first {
        let Some(line) = lines.next() else {
            return (None, Some(first));
        };
        start += line.chars().count();
    }
    let mut end = start;
    for number in first..=last {
        let Some(line) = lines.next() else {
            return ((start < end).then_some(start..end), Some(number));
        };
        let content = line.trim_end_matches(['\r', '\n']);
        end += if number == last && !content.is_empty() {
            content
        } else {
            line
        }
        .chars()
        .count();
    }
    ((start < end).then_some(start..end), None)
}
