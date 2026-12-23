use super::*;
use bruhs_models::{KnowledgeLink, KnowledgeLinkKind};
use std::sync::Weak;

#[derive(Default)]
pub(super) struct Projects {
    current: Option<Arc<KnowledgeLink>>,
    source: Weak<Content>,
    docs: Vec<String>,
    start: u64,
    rows: Rows,
    pub(super) expanded: bool,
}

impl Projects {
    pub(super) fn clear(&mut self) {
        *self = Self {
            start: self.start + self.docs.len() as u64,
            ..Default::default()
        };
    }

    fn refresh(&mut self, source: Arc<Content>, project: &TaskProject) {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.target_id == project.id && current.label == project.name)
            && self.source.ptr_eq(&Arc::downgrade(&source))
        {
            return;
        }
        self.clear();
        let Content::Knowledge(data) = source.as_ref() else {
            return;
        };
        self.source = Arc::downgrade(&source);
        self.current = Some(Arc::new(KnowledgeLink {
            kind: KnowledgeLinkKind::Project,
            target_id: project.id.clone(),
            label: project.name.clone(),
        }));
        let docs = data.documents.iter().filter(|doc| {
            doc.links
                .iter()
                .any(|link| link.kind == KnowledgeLinkKind::Project && link.target_id == project.id)
        });
        let mut items = Vec::new();
        for (id, doc) in (self.start..).zip(docs) {
            items.push(Item::new(id, doc.title.as_str()));
            self.docs.push(doc.id.clone());
        }
        self.rows = Rows::new(items).expect("project document row IDs");
    }

    pub(super) fn document(&self, id: u64) -> Option<&str> {
        self.docs
            .get(usize::try_from(id.checked_sub(self.start)?).ok()?)
            .map(String::as_str)
    }

    pub(super) fn owns(&self, link: &Arc<KnowledgeLink>) -> bool {
        self.current.as_ref().is_some_and(|p| Arc::ptr_eq(p, link))
    }

    fn view(&self) -> View<Action> {
        let Some(project) = self.current.as_ref() else {
            return spacer();
        };
        let name = label("knowledge-project-name", &project.label)
            .control_style(ControlStyle {
                text: appearance::small_label(),
                truncate_tail: true,
                ..Default::default()
            })
            .height(24);
        let create = button(
            "knowledge-project-new",
            "New project document",
            edit(Edit::NewProjectDocument(project.clone())),
        )
        .height(34)
        .control_style(row_style(icons::PLUS));
        let entries = if self.docs.is_empty() {
            spacer()
        } else {
            list_box(
                "knowledge-project-docs",
                "Project documents",
                self.rows.clone(),
                |id| edit(Edit::ProjectDocument(id)),
            )
        };
        column([name, create, entries]).gap(2)
    }
}

fn row_style(icon: &str) -> ControlStyle {
    ControlStyle {
        text: appearance::theme().body,
        leading: true,
        svg: Some(appearance::icon(icon, "").bytes),
        svg_spacing: 8,
        text_padding: Some((8, 0)),
        ..Default::default()
    }
}

fn folder(compact: bool) -> View<Action> {
    let title = "Choose project folder…";
    let button =
        button("knowledge-folder", title, Action::Projects).height(if compact { 34 } else { 30 });
    if compact {
        button
            .icon(appearance::icon(icons::FOLDER, "").bytes)
            .width(34)
    } else {
        button.control_style(row_style(icons::FOLDER))
    }
}

impl Sidebar {
    pub(crate) fn uses_workspace_picker(&self) -> bool {
        self.dock.page == Page::Tasks
            || (cfg!(target_os = "macos") && self.dock.page == Page::Knowledge)
    }

    pub(crate) fn knowledge_picker_available(&self) -> bool {
        self.dock.page == Page::Knowledge
            && self.dock.library.writable
            && matches!(self.dock.library.status, Status::Ready)
            && !self.dock.open()
    }

    pub(crate) fn refresh_knowledge_project(&mut self) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let library = &mut self.dock.library;
        if let (Some(data), Some(project)) = (
            library.knowledge.content(),
            self.dock.board.knowledge_project(),
        ) {
            library.project.refresh(data, project);
        } else {
            library.project.clear();
        }
    }

    pub(super) fn knowledge_navigation(&self) -> View<Action> {
        let library = &self.dock.library;
        let mut rows = Vec::from(library.knowledge.filters(true));
        if library.writable {
            rows.push(folder(false));
            rows.push(library.project.view());
        } else {
            rows.push(spacer());
        }
        let rows = column(rows).gap(4);
        if self.dock.boards.storage.is_some() {
            column([self.board_sections(), rows]).gap(8)
        } else {
            rows
        }
    }

    pub(super) fn compact_knowledge_navigation(&self) -> Option<View<Action>> {
        let library = &self.dock.library;
        if !cfg!(target_os = "macos")
            || library.editing()
            || !matches!(library.status, Status::Ready)
        {
            return None;
        }
        let mut buttons = Vec::new();
        if self.dock.boards.storage.is_some() {
            buttons.push(self.board_sections());
        }
        if library.writable {
            buttons.push(folder(!buttons.is_empty()));
            if library.project.current.is_some() {
                buttons.push(
                    button(
                        "knowledge-project-menu",
                        "Project documents",
                        edit(Edit::ToggleProject),
                    )
                    .icon(appearance::icon(icons::FILE_TEXT, "").bytes)
                    .width(34),
                );
            }
        }
        (!buttons.is_empty()).then(|| row(buttons).gap(4).height(34))
    }
}

impl Library {
    pub(super) fn project_page(&self) -> Option<View<Action>> {
        (self.project.expanded && self.project.current.is_some() && !self.editing()).then(|| {
            column([
                button(
                    "knowledge-project-back",
                    "← Knowledge",
                    edit(Edit::ToggleProject),
                )
                .height(34),
                self.project.view(),
            ])
            .gap(6)
            .padding(12)
        })
    }
}

impl Sidebar {
    pub(super) fn knowledge_home(
        &self,
        compact: bool,
        with_sidebar: bool,
        width: f64,
        height: f64,
        detail: Option<View<Action>>,
    ) -> View<Action> {
        let theme = appearance::theme();
        let small = width < 540.;
        let palette = appearance::prose().palette;
        let create = button("knowledge-new-document", "New document", editor::new_note())
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(palette.surface[0])),
                    ..appearance::small_action()
                },
                centered: true,
                ..Default::default()
            })
            .background(peel::Rgb::from_hex(palette.accent[4]))
            .corner_radius(7)
            .width(120)
            .height(32);
        let web = button("knowledge-new-source", "Web clip", editor::new_clip())
            .width(88)
            .height(32);
        let mut title = vec![
            self.dock_back(compact),
            heading("library-title", "Knowledge")
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        size: if width < 380. { 13 } else { 15 },
                        ..theme.heading
                    },
                    line_height: Some(20.),
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(20),
            button("library-reload", "Refresh", edit(Edit::Reload))
                .icon(appearance::icon(icons::REFRESH, "").bytes)
                .width(30),
            button("library-chat", "Chat", action(Event::Chat))
                .icon(appearance::icon(icons::MESSAGE_SQUARE, "").bytes)
                .width(30),
        ];
        let mut actions = Vec::new();
        if small {
            actions.push(row([spacer(), web, create]).gap(6).height(32));
        } else {
            title.extend([web, create]);
        }
        let mut content = vec![
            row(title)
                .center_items()
                .gap(6)
                .height(44)
                .padding_xy(if small { 8 } else { 16 }, 6),
            spacer()
                .height(1)
                .background(appearance::card_ring(theme.window)),
        ];
        if !with_sidebar {
            actions.extend(self.compact_knowledge_navigation());
        }
        if let Some(detail) = detail {
            content.extend(actions);
            content.push(detail);
        } else {
            actions.push(
                self.dock
                    .library
                    .knowledge
                    .results(width - 8., height, with_sidebar),
            );
            content.push(
                column(actions)
                    .gap(6)
                    .padding_xy(if small { 10 } else { 20 }, if small { 6 } else { 20 }),
            );
        }
        row(with_sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([column(content).gap(0)]))
        .gap(0)
    }
}
