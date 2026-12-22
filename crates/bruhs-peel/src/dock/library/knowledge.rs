use super::*;
use bruhs_models::{
    logic::knowledge_library::{last_page, Card},
    models::ui::KnowledgeKindFilter as Kind,
};
use peel::{document, input, TextBuffer, TextSnapshot, TextStyle};
use std::collections::HashMap;

mod cards;
mod related;
mod selection;

#[cfg(test)]
mod tests;

const SEARCH: Key = "knowledge-search";
const LIST: Key = "knowledge-list";
const DETAIL: Key = "knowledge-detail";

#[derive(Clone)]
pub(crate) enum Edit {
    Query(String),
    Filter(Kind),
    Page(Kind, usize),
    Open(u64),
    Related(related::Event),
    Back,
}

fn change(event: Edit) -> Action {
    super::edit(super::Edit::Knowledge(event))
}

#[derive(Default)]
struct Section {
    matches: Vec<usize>,
    page: usize,
}

impl Section {
    fn search(&mut self, index: &Index, query: &str, retain: Option<&str>) {
        self.matches = index.matching(query);
        self.page = retain
            .and_then(|id| index.page_of(&self.matches, id))
            .unwrap_or_else(|| self.page.min(last_page(self.matches.len())));
    }

    fn pager(&self, kind: Kind, keys: [Key; 3]) -> Option<View<Action>> {
        let last = last_page(self.matches.len());
        if last == 0 {
            return None;
        }
        let [prev, status, next] = keys;
        Some(
            row([
                button(
                    prev,
                    "Previous",
                    change(Edit::Page(kind, self.page.saturating_sub(1))),
                )
                .enabled(self.page != 0)
                .width(80),
                label(
                    status,
                    format!("{}  {} / {}", kind.label(), self.page + 1, last + 1),
                )
                .control_style(ControlStyle {
                    centered: true,
                    ..Default::default()
                }),
                button(next, "Next", change(Edit::Page(kind, self.page + 1)))
                    .enabled(self.page < last)
                    .width(58),
            ])
            .height(32)
            .no_shrink()
            .gap(4)
            .center_items(),
        )
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    kind: Kind,
    id: String,
}

struct Detail {
    target: Target,
    row: u64,
    text: TextSnapshot,
    has_history: bool,
    has_files: bool,
    original: Option<Arc<str>>,
    link_error: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Access {
    pub(super) writable: bool,
    pub(super) files: bool,
    pub(super) ask: bool,
    pub(super) links: bool,
}

#[derive(Default)]
pub(super) struct State {
    data: Option<Arc<Content>>,
    query: String,
    kind: Kind,
    documents: Section,
    sources: Section,
    rows: Option<Rows>,
    compact_rows: Option<Box<Rows>>,
    targets: Vec<Target>,
    pub(super) next: u64,
    split_visible: std::cell::Cell<bool>,
    detail: Option<Detail>,
    related: Option<related::Panel>,
    trail: Vec<related::Origin>,
}

enum Record<'a> {
    Document(&'a KnowledgeDocument, &'a [SourceClip]),
    Source(&'a SourceClip),
}

impl State {
    pub(super) fn board_position(&self, source: PathBuf) -> BoardPosition {
        BoardPosition {
            source,
            query: self.query.clone(),
            filter: self.kind,
            pages: [self.documents.page, self.sources.page],
            selection: self
                .detail
                .as_ref()
                .map(|d| (d.target.kind, d.target.id.clone())),
        }
    }
    pub(super) fn resume_position(&mut self, mark: BoardPosition) {
        self.kind = mark.filter;
        self.query = mark.query;
        [self.documents.page, self.sources.page] = mark.pages;
    }
    #[cfg(target_os = "macos")]
    pub(super) fn reopen(
        &mut self,
        content: Arc<Content>,
        mut mark: BoardPosition,
        cx: &mut Context<Action>,
    ) {
        let selected = mark.selection.take().map(|(kind, id)| Target { kind, id });
        self.resume_position(mark);
        if let Some(index) = self.index_content(content, selected) {
            if let Some(item) = self.rows.as_ref().and_then(|rows| rows.items().get(index)) {
                cx.select(LIST, item.id);
            }
        }
        cx.focus(SEARCH);
    }

    pub(super) fn focus_after_edit(&self) -> Key {
        if self.detail.is_some() {
            DETAIL
        } else {
            SEARCH
        }
    }

    pub(super) fn content(&self) -> Option<Arc<Content>> {
        self.data.clone()
    }

    fn selected(&self) -> Option<Record<'_>> {
        let detail = &self.detail.as_ref()?.target;
        let Content::Knowledge(data) = self.data.as_deref()? else {
            return None;
        };
        match detail.kind {
            Kind::Documents => data
                .documents
                .iter()
                .find(|d| d.id == detail.id)
                .map(|d| Record::Document(d, &data.sources)),
            Kind::Sources => data
                .sources
                .iter()
                .find(|s| s.id == detail.id)
                .map(Record::Source),
            Kind::All => None,
        }
    }

    pub(super) fn current(&self) -> Option<editor::Original> {
        Some(match self.selected()? {
            Record::Document(doc, _) => editor::Original::Document(Arc::new(doc.clone())),
            Record::Source(source) => editor::Original::Source(Arc::new(source.clone())),
        })
    }

    pub(super) fn contains_row(&self, id: u64) -> bool {
        self.rows
            .as_ref()
            .is_some_and(|rows| rows.position(id).is_some())
    }

    pub(super) fn inline_target(&self) -> Option<(Kind, &str)> {
        let target = &self.detail.as_ref()?.target;
        self.related
            .is_none()
            .then_some((target.kind, target.id.as_str()))
    }

    pub(super) fn original(&self) -> Option<Arc<str>> {
        self.detail.as_ref()?.original.clone()
    }

    pub(super) fn link_error(&self) -> Option<&'static str> {
        self.detail.as_ref()?.link_error
    }

    pub(super) fn backlinks(&self, kind: Kind) -> View<Action> {
        related::button_for(kind)
    }

    pub(super) fn agent_prompt(&self) -> Option<String> {
        Some(match self.selected()? {
            Record::Document(doc, sources) => bruhs_models::document_agent_prompt(doc, sources),
            Record::Source(source) => bruhs_models::source_clip_agent_prompt(source),
        })
    }

    pub(super) fn open_saved(&mut self, kind: Kind, id: &str, cx: &mut Context<Action>) -> bool {
        if let Some(index) = self
            .targets
            .iter()
            .position(|target| target.kind == kind && target.id == id)
        {
            self.leave_related();
            self.open(index, cx);
            return self.detail.is_some();
        }
        let Some(content) = self.content() else {
            return false;
        };
        let Content::Knowledge(data) = content.as_ref() else {
            return false;
        };
        let present = match kind {
            Kind::Documents => data.documents.iter().any(|record| record.id == id),
            Kind::Sources => data.sources.iter().any(|record| record.id == id),
            Kind::All => false,
        };
        if !present {
            return false;
        }
        self.leave_related();
        self.saved(content, kind, id.to_owned(), cx);
        self.detail.is_some()
    }

    pub(super) fn saved(
        &mut self,
        content: Arc<Content>,
        kind: Kind,
        id: String,
        cx: &mut Context<Action>,
    ) {
        let target = Target { kind, id };
        if self.detail.as_ref().is_some_and(|d| d.target == target)
            && self.refresh_hidden(&content, cx)
        {
            return;
        }
        if self.detail.as_ref().is_none_or(|d| d.target != target) {
            self.leave_related();
        }
        self.select_saved(content, target, cx);
    }

    fn select_saved(&mut self, content: Arc<Content>, target: Target, cx: &mut Context<Action>) {
        if self.kind != Kind::All && self.kind != target.kind {
            self.kind = Kind::All;
        }
        self.select_content(content.clone(), Some(target.clone()), cx);
        if self.detail.is_none() && !self.query.is_empty() {
            self.query.clear();
            self.select_content(content, Some(target), cx);
        }
    }

    pub(super) fn load(&mut self, content: Arc<Content>, cx: &mut Context<Action>) {
        if self.refresh_hidden(&content, cx) {
            return;
        }
        let panel = self.related.take();
        let selected = self.detail.take().map(|d| d.target);
        self.select_content(content, selected, cx);
        if self.detail.is_none() {
            self.return_to_origin(cx);
        } else if let Some(panel) = panel {
            self.show_related(panel.tab, panel.query, cx);
        }
    }

    fn select_content(
        &mut self,
        content: Arc<Content>,
        selected: Option<Target>,
        cx: &mut Context<Action>,
    ) {
        if let Some(index) = self.index_content(content, selected) {
            self.open(index, cx);
        } else {
            cx.focus(SEARCH);
        }
    }

    fn index_content(&mut self, content: Arc<Content>, selected: Option<Target>) -> Option<usize> {
        let Content::Knowledge(data) = content.as_ref() else {
            return None;
        };
        let retain = |kind| {
            selected
                .as_ref()
                .filter(|t| t.kind == kind)
                .map(|t| t.id.as_str())
        };
        self.documents
            .search(&data.document_index, &self.query, retain(Kind::Documents));
        self.sources
            .search(&data.source_index, &self.query, retain(Kind::Sources));
        self.data = Some(content);
        self.refresh();
        selected.and_then(|target| self.targets.iter().position(|t| *t == target))
    }

    fn refresh(&mut self) {
        let Some(Content::Knowledge(data)) = self.data.as_deref() else {
            return;
        };
        self.detail = None;
        self.related = None;
        self.targets.clear();
        let mut items = Vec::new();
        for (kind, section, index) in [
            (Kind::Documents, &self.documents, &data.document_index),
            (Kind::Sources, &self.sources, &data.source_index),
        ] {
            if self.kind != Kind::All && self.kind != kind {
                continue;
            }
            for (position, card) in index
                .page(&section.matches, section.page)
                .into_iter()
                .enumerate()
            {
                let id = self.next;
                self.next += 1;
                items.push(if cfg!(target_os = "macos") {
                    cards::item(
                        id,
                        kind,
                        &card,
                        (position == 0).then_some(section.matches.len()),
                    )
                } else {
                    card_item(id, kind, &card)
                });
                self.targets.push(Target { kind, id: card.id });
            }
        }
        let rows = Rows::new(items).expect("distinct knowledge row identifiers");
        self.rows = Some(if cfg!(target_os = "macos") {
            self.compact_rows = Some(Box::new(cards::styled::<true>(rows.clone())));
            cards::styled::<false>(rows)
        } else {
            rows
        });
    }

    fn open(&mut self, index: usize, cx: &mut Context<Action>) {
        let Some(Content::Knowledge(data)) = self.data.as_deref() else {
            return;
        };
        let Some(target) = self.targets.get(index) else {
            return;
        };
        let Some(item) = self.rows.as_ref().and_then(|rows| rows.items().get(index)) else {
            return;
        };
        if self.detail.as_ref().is_none_or(|d| d.row != item.id) {
            let Some(detail) = Detail::render(data, target, item.id) else {
                return;
            };
            self.detail = Some(detail);
        }
        cx.select(LIST, item.id);
        cx.focus(DETAIL);
    }

    fn current_link(&mut self, url: &Arc<str>) -> Option<&mut Detail> {
        if self.related.is_some() {
            return None;
        }
        self.detail.as_mut().filter(|detail| {
            detail
                .original
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, url))
        })
    }

    pub(super) fn visit(
        &mut self,
        url: Arc<str>,
        host: &Arc<dyn crate::panel::Backend>,
        cx: &mut Context<Action>,
    ) {
        let Some(detail) = self.current_link(&url) else {
            return;
        };
        let host = host.clone();
        if cx.submit("knowledge-open", move || {
            let ok = host.open_preview(&url).is_ok();
            edit(super::Edit::OriginalOpened(url, ok))
        }) {
            detail.link_error = None;
        } else {
            cx.announce("A link is already opening.");
        }
    }

    pub(super) fn opened(&mut self, url: &Arc<str>, ok: bool, cx: &mut Context<Action>) {
        if let Some(detail) = self.current_link(url) {
            detail.link_error = (!ok).then_some("Couldn’t open the original link.");
            if let Some(message) = detail.link_error {
                cx.announce(message);
            }
        }
    }

    pub(super) fn cancel(&self) -> Option<Action> {
        if self.detail.is_some() {
            Some(change(Edit::Back))
        } else if !self.query.is_empty() {
            Some(change(Edit::Query(String::new())))
        } else {
            None
        }
    }

    pub(super) fn update(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let Some(Content::Knowledge(data)) = self.data.as_deref() else {
            return;
        };
        match edit {
            Edit::Query(query) => {
                self.trail.clear();
                self.query = query;
                self.documents.page = 0;
                self.sources.page = 0;
                self.documents
                    .search(&data.document_index, &self.query, None);
                self.sources.search(&data.source_index, &self.query, None);
                self.refine(cx);
                if self.query.is_empty() {
                    cx.focus(SEARCH)
                }
            }
            Edit::Filter(kind) => {
                self.leave_related();
                if self.kind != kind {
                    self.kind = kind;
                    self.refine(cx);
                } else if !self.split_visible.get() {
                    self.detail = None;
                }
                cx.focus(SEARCH);
            }
            Edit::Page(kind, page) => {
                if self.kind != Kind::All && self.kind != kind {
                    return;
                }
                let section = match kind {
                    Kind::Documents => &mut self.documents,
                    Kind::Sources => &mut self.sources,
                    Kind::All => return,
                };
                if page > last_page(section.matches.len()) || section.page.abs_diff(page) != 1 {
                    return;
                }
                section.page = page;
                self.leave_related();
                self.refine(cx);
                if let Some(index) = self.targets.iter().position(|target| target.kind == kind) {
                    if let Some(item) = self.rows.as_ref().and_then(|rows| rows.items().get(index))
                    {
                        cx.select(LIST, item.id);
                    }
                }
                cx.focus(LIST);
            }
            Edit::Open(id) => {
                if let Some(index) = self.rows.as_ref().and_then(|rows| rows.position(id)) {
                    self.leave_related();
                    self.open(index, cx);
                }
            }
            Edit::Related(event) => self.related_event(event, cx),
            Edit::Back => {
                if self.related.take().is_some() {
                    cx.focus(DETAIL);
                } else if !self.trail.is_empty() {
                    self.return_to_origin(cx);
                } else if let Some(detail) = self.detail.take() {
                    if self
                        .rows
                        .as_ref()
                        .is_some_and(|rows| rows.position(detail.row).is_some())
                    {
                        cx.select(LIST, detail.row);
                        cx.focus(LIST);
                    } else {
                        cx.focus(SEARCH);
                    }
                }
            }
        }
    }

    pub(super) fn has_detail(&self) -> bool {
        self.detail.is_some()
    }
    pub(super) fn filters(&self, sidebar: bool) -> [View<Action>; 3] {
        let theme = appearance::theme();
        let native_sidebar = cfg!(target_os = "macos") && sidebar;
        let (docs, sources) = match self.data.as_deref() {
            Some(Content::Knowledge(data)) if native_sidebar => {
                (data.documents.len(), data.sources.len())
            }
            _ => (self.documents.matches.len(), self.sources.matches.len()),
        };
        Kind::ALL.map(|kind| {
            let (key, icon, count) = match kind {
                Kind::All => ("knowledge-all", icons::BOOK_OPEN, docs + sources),
                Kind::Documents => ("knowledge-documents", icons::FILE_TEXT, docs),
                Kind::Sources => ("knowledge-sources", icons::BOOKMARK, sources),
            };
            let title = if sidebar && !native_sidebar {
                format!("{}   {count}", kind.label())
            } else {
                kind.label().to_owned()
            };
            let control = button(key, &title, change(Edit::Filter(kind)))
                .height(if native_sidebar { 36 } else { 32 })
                .radio_group("knowledge-kind-filter", kind == self.kind)
                .control_style(ControlStyle {
                    text: if sidebar {
                        theme.body
                    } else {
                        appearance::small_action()
                    },
                    accessibility_label: (native_sidebar && count > 0)
                        .then(|| format!("{title}, {count}")),
                    trailing_caption: (native_sidebar && count > 0).then(|| {
                        (
                            count.to_string(),
                            TextStyle {
                                size: 12,
                                ..theme.secondary
                            },
                        )
                    }),
                    leading: sidebar,
                    centered: !sidebar,
                    svg: sidebar.then(|| appearance::icon(icon, "").bytes),
                    svg_spacing: 8,
                    text_padding: sidebar.then_some((8, 0)),
                    ..Default::default()
                });
            if kind == self.kind {
                control.background(theme.selection).corner_radius(7)
            } else {
                control
            }
        })
    }

    pub(super) fn sidebar(&self) -> View<Action> {
        column(self.filters(true).into_iter().chain([spacer()]))
            .gap(4)
            .padding(8)
    }

    fn search_field(&self) -> View<Action> {
        input(SEARCH, "Search knowledge or #tag", &self.query, |text| {
            change(Edit::Query(text))
        })
        .navigates(LIST)
        .height(34)
    }

    fn match_count(&self) -> String {
        let count = |n: usize, noun: &str| format!("{n} {noun}{}", if n == 1 { "" } else { "s" });
        let documents = count(self.documents.matches.len(), "document");
        let sources = count(self.sources.matches.len(), "source");
        match self.kind {
            Kind::All => format!("{documents} · {sources}"),
            Kind::Documents => documents,
            Kind::Sources => sources,
        }
    }

    fn append_pagers(&self, views: &mut Vec<View<Action>>) {
        if self.kind != Kind::Sources {
            views.extend(self.documents.pager(
                Kind::Documents,
                [
                    "knowledge-document-prev",
                    "knowledge-document-page",
                    "knowledge-document-next",
                ],
            ));
        }
        if self.kind != Kind::Documents {
            views.extend(self.sources.pager(
                Kind::Sources,
                [
                    "knowledge-source-prev",
                    "knowledge-source-page",
                    "knowledge-source-next",
                ],
            ));
        }
    }

    fn browse(&self, with_sidebar: bool, writable: bool) -> View<Action> {
        let mut views = vec![self.search_field()];
        if writable {
            views.push(
                row([
                    button("knowledge-new-document", "New document", editor::new_note()),
                    button("knowledge-new-source", "New source", editor::new_clip()),
                ])
                .gap(6)
                .height(32),
            );
        }
        if !with_sidebar {
            views.push(row(self.filters(false)).gap(4).height(32));
        }
        if !self.query.trim().is_empty() {
            views.push(
                label("knowledge-match-count", self.match_count())
                    .height(20)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    }),
            );
        }
        if let Some(rows) = self.rows.as_ref().filter(|rows| !rows.items().is_empty()) {
            let list = list_box(LIST, "Knowledge results", rows.clone(), |id| {
                change(Edit::Open(id))
            });
            views.push(if let Some(selected) = &self.detail {
                list.initial_selection(selected.row)
                    .active_row(selected.row)
            } else {
                list
            });
            self.append_pagers(&mut views);
        } else {
            let message = if !self.query.trim().is_empty() {
                "No matching documents or sources"
            } else {
                match self.kind {
                    Kind::All => "No documents or sources yet",
                    Kind::Documents => "No documents yet",
                    Kind::Sources => "No sources yet",
                }
            };
            views.push(label("knowledge-empty", message).height(42));
            views.push(spacer());
        }
        column(views).gap(8)
    }

    pub(super) fn view(&self, width: f64, with_sidebar: bool, access: Access) -> View<Action> {
        let writable = access.writable;
        let Some(selected) = &self.detail else {
            return self.browse(with_sidebar, writable);
        };
        if let Some(panel) = &self.related {
            return self.split(width, with_sidebar, writable, panel.view());
        }
        let tools = writable && selected.target.kind == Kind::Documents;
        let header = row([
            button("knowledge-back", "Back", change(Edit::Back)).width(72),
            heading(
                "knowledge-kind",
                if selected.target.kind == Kind::Documents {
                    "Document"
                } else {
                    "Source"
                },
            ),
            related::button_for(selected.target.kind),
        ]
        .into_iter()
        .chain(
            writable.then(|| button("knowledge-edit", "Edit", editor::edit_current()).width(62)),
        ))
        .height(32)
        .center_items();
        let actions = tools.then(|| {
            row([
                button(
                    "knowledge-citations",
                    "Citations",
                    editor::command(editor::Command::ShowCitations),
                ),
                button(
                    "knowledge-links",
                    "Links",
                    editor::command(editor::Command::ShowLinks),
                ),
                button(
                    "knowledge-history",
                    "History",
                    editor::command(editor::Command::ShowHistory),
                )
                .enabled(selected.has_history),
            ])
            .height(32)
            .gap(6)
        });
        let commands = row(std::iter::once(
            button("knowledge-ask", "Ask agent", edit(super::Edit::Ask)).enabled(access.ask),
        )
        .chain(
            selected
                .original
                .as_ref()
                .filter(|_| access.links)
                .map(|url| {
                    button(
                        "knowledge-original",
                        "Open original",
                        edit(super::Edit::VisitOriginal(url.clone())),
                    )
                }),
        )
        .chain((tools && access.files).then(|| {
            button(
                "knowledge-files",
                "Files",
                editor::command(editor::Command::ShowFiles),
            )
        }))
        .chain(writable.then(|| {
            button(
                "knowledge-delete",
                "Delete",
                editor::command(editor::Command::Delete),
            )
            .enabled(access.files || !selected.has_files)
        })))
        .height(32)
        .gap(6);
        let error = selected
            .link_error
            .map(|message| label("knowledge-open-error", message).height(24));
        let reader = column(
            std::iter::once(header)
                .chain(actions)
                .chain([commands])
                .chain(error)
                .chain([document(DETAIL, "Knowledge details", selected.text.clone())]),
        )
        .gap(6);
        self.split(width, with_sidebar, writable, reader)
    }

    fn split(
        &self,
        width: f64,
        with_sidebar: bool,
        writable: bool,
        reader: View<Action>,
    ) -> View<Action> {
        let split = width >= 660.;
        self.split_visible
            .set(cfg!(target_os = "macos") && split && self.related.is_none());
        if split {
            if cfg!(target_os = "macos") {
                row([self.browser_column(with_sidebar), reader]).gap(16)
            } else {
                row([self.browse(with_sidebar, writable).width(320), reader]).gap(16)
            }
        } else {
            reader
        }
    }
}

fn card_item(id: u64, kind: Kind, card: &Card) -> Item {
    let mut line = if kind == Kind::Sources {
        format!("Source: {}", card.detail)
    } else {
        "Document".to_owned()
    };
    for tag in &card.tags {
        line.push_str(" #");
        line.push_str(tag);
    }
    if !card.preview.is_empty() {
        line.push_str(", ");
        line.push_str(&card.preview.replace(['\r', '\n'], " "));
    }
    Item::new(id, card.title.as_str()).detail(line)
}

fn snapshot(data: &Documents, target: &Target) -> Option<(TextSnapshot, bool, bool)> {
    let mut has_files = false;
    let mut has_history = false;
    let p = appearance::prose();
    let mut text = TextBuffer::default();
    let strong = TextStyle {
        font: p.strong,
        ..p.body
    };
    let mut header = |title: &str, tags: &[String]| {
        text.push_styled(
            title,
            TextStyle {
                font: p.heading,
                size: 20,
                ..p.body
            },
        );
        if !tags.is_empty() {
            text.push_styled(&format!("\n#{}", tags.join(" #")), strong);
        }
        text.push("\n\n");
    };
    match target.kind {
        Kind::Documents => {
            let doc = data.documents.iter().find(|d| d.id == target.id)?;
            has_history = !doc.versions.is_empty();
            header(&doc.title, &doc.tags);
            text.push_styled(&doc.body_markdown, p.body);
            if !doc.links.is_empty() {
                text.push_styled("\n\nLinks", strong);
                for link in &doc.links {
                    text.push_styled(&format!("\n{}: {}", link.kind.label(), link.label), p.body);
                }
            }
            has_files = !doc.attachments.is_empty();
            if has_files {
                text.push_styled("\n\nAttachments", strong);
                for attachment in &doc.attachments {
                    text.push_styled(
                        &format!(
                            "\n{}: {}",
                            attachment.file_name,
                            bruhs_models::backup::format_bytes(attachment.size_bytes)
                        ),
                        p.body,
                    );
                }
            }
            if !doc.citations.is_empty() {
                let mut clips: HashMap<_, _> = doc
                    .citations
                    .iter()
                    .map(|cite| (cite.clip_id.as_str(), None))
                    .collect();
                for source in &data.sources {
                    if let Some(found) = clips.get_mut(source.id.as_str()) {
                        *found = Some(source);
                    }
                }
                let mut first = true;
                for citation in &doc.citations {
                    let Some(Some(clip)) = clips.get(citation.clip_id.as_str()) else {
                        continue;
                    };
                    if first {
                        text.push_styled("\n\nCitations", strong);
                        first = false;
                    }
                    text.push_styled(&format!("\n\n{}\n{}", clip.title, clip.source_url), p.body);
                    for field in [&citation.locator, &citation.note] {
                        if !field.is_empty() {
                            text.push_styled(&format!("\n{field}"), p.body);
                        }
                    }
                }
            }
        }
        Kind::Sources => {
            let source = data.sources.iter().find(|s| s.id == target.id)?;
            header(&source.title, &source.tags);
            for line in [
                source.source_url.as_str(),
                &source.source_name,
                &source.author,
                source.published_on.as_deref().unwrap_or_default(),
            ] {
                if !line.is_empty() {
                    text.push_styled(line, p.body);
                    text.push("\n");
                }
            }
            text.push("\n");
            text.push_styled(&source.excerpt, p.body);
        }
        Kind::All => return None,
    }
    Some((text.snapshot().start_at_top(true), has_history, has_files))
}
