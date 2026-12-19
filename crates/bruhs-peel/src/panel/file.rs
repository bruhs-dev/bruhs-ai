use super::{Action, Backend, Context, Event, Page, Panel, Read, Sidebar, Tool, READ};
use bruhs_models::logic::attachments::{upload_label, UploadedFile};
use std::{
    path::{Component, Path},
    sync::Arc,
};

pub(crate) struct Attachment {
    pub thread: u64,
    pub root: String,
    pub message: usize,
    pub at: usize,
    pub file: UploadedFile,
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
    fn current(&self, sidebar: &Sidebar) -> bool {
        let thread = &sidebar.threads[&sidebar.current];
        thread.key == self.thread
            && thread.reply.project_path() == self.root
            && thread.reply.attachment(self.message, self.at) == Some(&self.file)
    }
}

impl Sidebar {
    pub(super) fn open_attachment(&mut self, link: Arc<Attachment>, cx: &mut Context<Action>) {
        if self.live.is_none()
            || self.dock.page != crate::dock::Page::Chat
            || self.dock.open()
            || self.prompts.is_open()
            || !link.current(self)
            || !self.threads[&self.current].reply.actions().iter().any(|a| {
                matches!(&a.action, Action::Panel(Event::Attachment(current)) if Arc::ptr_eq(current, &link))
            })
        {
            return;
        }
        self.panel.file = Some(OpenFile::Attachment(link));
        self.show_tool(Tool::File, cx);
    }

    pub(crate) fn discard_stale_attachment(&mut self, cx: &mut Context<Action>) {
        if matches!(&self.panel.file, Some(OpenFile::Attachment(link)) if !link.current(self)) {
            self.panel.file = None;
            self.panel.tabs.retain(|tool| *tool != Tool::File);
            if self.panel.active == Tool::File {
                self.close_panel(cx);
                self.panel.active = Tool::Launcher;
            }
        }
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
        let thread = &self.threads[&self.current];
        let project = thread
            .project
            .and_then(|i| self.projects.get(i))
            .filter(|project| {
                !live.missing_project(thread)
                    && !link.root.is_empty()
                    && (project.path == link.root
                        || thread.reply.place().worktree.as_ref() == Some(&link.root))
            })
            .map(|project| project.path.clone());
        let store = live.store.clone();
        let trust = self.trust.host.clone();
        let worktrees = live.places.host.clone();
        self.panel.busy = true;
        cx.latest(READ, move || {
            let result = link.read(
                service.as_ref(),
                store.as_ref(),
                project.as_deref(),
                trust.as_deref(),
                worktrees.as_deref(),
            );
            Action::Panel(Event::Loaded(Arc::new(result)))
        });
    }
}

impl Attachment {
    fn read(
        &self,
        service: &dyn Backend,
        store: Option<&crate::chat::FileStore>,
        project: Option<&str>,
        trust: Option<&dyn crate::chat::WorkspaceTrustHost>,
        worktrees: Option<&dyn crate::chat::WorktreeHost>,
    ) -> Result<Page, String> {
        let file = &self.file;
        if !local_path(&file.path) || upload_label(&file.name) != file.name {
            return Err("Invalid attachment path.".into());
        }
        let path = Path::new(&file.path);
        if path.is_absolute() && store.is_some_and(|store| store.accepts(file)) {
            return service.read("", Read::Upload(file.path.clone()));
        }
        let project = project.ok_or("This file is not a Bruhs upload.")?;
        let root = Path::new(&self.root);
        let relative = if path.is_absolute() {
            path.strip_prefix(root)
                .map_err(|_| "This file is outside the current checkout.")?
        } else {
            path
        };
        if !root.is_absolute()
            || !Path::new(project).is_absolute()
            || !local_path(&self.root)
            || !local_path(project)
            || !relative
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err("Invalid project file path.".into());
        }
        let trust = trust.ok_or("Workspace trust is unavailable.")?;
        let trusted = |path: &str| {
            let status = trust.inspect(Path::new(path));
            status.trusted && status.path == path
        };
        if !trusted(&self.root) || (project != self.root && !trusted(project)) {
            return Err("Trust this folder to preview project attachments.".into());
        }
        if project != self.root {
            worktrees
                .ok_or("Cannot verify this worktree.")?
                .reuse(Path::new(project), root)?;
        }
        service.read(
            &self.root,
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
        let available = f64::from(panel.width.saturating_sub(17).max(1));
        let scale = (available / f64::from(self.width))
            .min((panel.bounds.height - 112.).max(1.) / f64::from(self.height))
            .min(1.);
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
