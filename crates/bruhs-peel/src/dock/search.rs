use super::*;
use bruhs_models::{SearchHit, SearchIndex, SearchKind as Kind};
use peel::{TextBuffer, TextSnapshot};
use std::sync::Arc;
mod index;
mod view;

const READ: Key = "workspace-search-read";
const QUERY: Key = "search-query";
const LIST: Key = "search-results";
const LIMIT: usize = 50;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Chat,
    Inbox,
    Tasks,
    Calendar,
    Meetings,
    Knowledge,
    People,
    Life,
}
const FILTERS: [Filter; 9] = [
    Filter::All,
    Filter::Chat,
    Filter::Inbox,
    Filter::Tasks,
    Filter::Calendar,
    Filter::Meetings,
    Filter::Knowledge,
    Filter::People,
    Filter::Life,
];

impl Filter {
    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Thread => Self::Chat,
            Kind::Conversation => Self::Inbox,
            Kind::Task | Kind::Project => Self::Tasks,
            Kind::Event | Kind::SchedulingLink => Self::Calendar,
            Kind::Meeting | Kind::MeetingNote | Kind::Transcript => Self::Meetings,
            Kind::Document | Kind::Clip => Self::Knowledge,
            Kind::Person => Self::People,
            Kind::Finance | Kind::Health => Self::Life,
        }
    }
    fn includes(self, hit: &SearchHit) -> bool {
        self == Self::All || self == Self::of(hit.document.kind)
    }
}

#[derive(Clone)]
pub(crate) enum Edit {
    Refresh,
    Loaded(Result<Arc<index::Catalog>, ()>),
    Query(String),
    Filter(Filter),
    Open(u64),
    Cancel,
}

fn edit(event: Edit) -> Action {
    action(Event::Search(event))
}

#[derive(Default)]
pub(crate) struct Search {
    query: String,
    filter: Filter,
    local: SearchIndex,
    saved: Arc<index::Catalog>,
    loading: bool,
    failed: bool,
    first: u64,
    hits: Vec<SearchHit>,
    rows: Rows,
    detail: Option<(Arc<bruhs_models::SearchDocument>, TextSnapshot)>,
}

impl Search {
    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ);
        *self = Self {
            first: self.first + LIMIT as u64,
            ..Self::default()
        };
    }

    fn visible(&self) -> impl Iterator<Item = &SearchHit> {
        self.hits.iter().filter(|hit| self.filter.includes(hit))
    }
    fn rank(&mut self, cx: &mut Context<Action>) {
        self.hits = self.local.search(&self.query, LIMIT);
        self.hits
            .extend(self.saved.index.search(&self.query, LIMIT));
        self.hits
            .sort_by_key(|hit| std::cmp::Reverse((hit.score, hit.document.updated_at_ms)));
        self.hits.truncate(LIMIT);
        self.select_first(cx);
    }
    fn select_first(&mut self, cx: &mut Context<Action>) {
        self.first += LIMIT as u64;
        self.rows = self.results();
        self.detail = None;
        if !self.rows.items().is_empty() {
            cx.select(LIST, self.first);
        }
    }
}

impl Sidebar {
    pub(crate) fn open_search(&mut self, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        self.dock.page = Page::Search;
        let path = self.dock.library.source.clone();
        let local = index::local(self);
        let search = &mut self.dock.search;
        search.local = local;
        search.saved = Arc::default();
        search.loading = path.is_some();
        search.failed = false;
        search.rank(cx);
        if let Some(path) = path {
            cx.latest(READ, move || {
                edit(Edit::Loaded(index::read(&path).map(Arc::new)))
            });
        }
        cx.focus(QUERY);
    }

    pub(crate) fn search_cancel(&self) -> Option<Action> {
        (self.dock.page == Page::Search).then(|| edit(Edit::Cancel))
    }

    pub(super) fn search_event(&mut self, cmd: Edit, cx: &mut Context<Action>) {
        if self.dock.page != Page::Search || (self.dock.open() && !matches!(cmd, Edit::Loaded(_))) {
            return;
        }
        let search = &mut self.dock.search;
        match cmd {
            Edit::Refresh => self.open_search(cx),
            Edit::Loaded(result) if search.loading => {
                search.loading = false;
                match result {
                    Ok(data) => search.saved = data,
                    Err(()) => search.failed = true,
                }
                let detail = search.detail.take();
                search.rank(cx);
                search.detail = detail;
            }
            Edit::Loaded(_) => {}
            Edit::Query(query) => {
                search.query = query;
                search.rank(cx);
            }
            Edit::Filter(filter) => {
                search.filter = filter;
                search.select_first(cx);
                cx.focus(QUERY);
            }
            Edit::Open(id) => {
                if search.detail.is_some() {
                    return;
                }
                let Some(i) = id
                    .checked_sub(search.first)
                    .and_then(|n| usize::try_from(n).ok())
                else {
                    return;
                };
                let Some(hit) = search.visible().nth(i).cloned() else {
                    return;
                };
                if let Err(error) = self.open_hit(hit, cx) {
                    cx.announce(&error);
                    cx.focus(QUERY);
                }
            }
            Edit::Cancel => {
                if let Some((doc, _)) = search.detail.take() {
                    if let Some(index) = search
                        .visible()
                        .position(|hit| Arc::ptr_eq(&doc, &hit.document))
                    {
                        cx.select(LIST, search.first + index as u64);
                    }
                } else if !search.query.is_empty() {
                    search.query.clear();
                    search.rank(cx);
                } else {
                    cx.emit(action(Event::Chat));
                    return;
                }
                cx.focus(QUERY);
            }
        }
    }
    fn open_hit(&mut self, hit: SearchHit, cx: &mut Context<Action>) -> Result<(), String> {
        let doc = hit.document;
        let id = &doc.id;
        match doc.kind {
            Kind::Thread => {
                let thread = self
                    .active_ids()
                    .find(|&key| key == id)
                    .map(|id| self.threads[id].key)
                    .ok_or("This thread is no longer available.")?;
                self.activate_thread(thread, cx);
            }
            Kind::Task => return self.open_task_record(id, cx),
            Kind::Project => return self.open_project_record(id, cx),
            Kind::Event => return self.open_event_record(id, cx),
            Kind::MeetingNote => return self.open_meeting_record(id, cx),
            Kind::Document if !self.dock.search.saved.captured_notes.contains(id) => {
                return self.open_library_record(Page::Knowledge, id, cx)
            }
            Kind::Clip => {
                return self.open_saved_record(
                    Page::Knowledge,
                    bruhs_models::models::ui::KnowledgeKindFilter::Sources,
                    id,
                    cx,
                )
            }
            Kind::Person => return self.open_library_record(Page::People, id, cx),
            _ => {
                let mut text = TextBuffer::default();
                let theme = appearance::theme();
                text.push_styled(&doc.title, theme.heading);
                text.push("\n");
                text.push_styled(&doc.subtitle, theme.secondary);
                text.push("\n\n");
                text.push(&doc.body);
                self.dock.search.detail = Some((doc, text.snapshot()));
                cx.focus("search-return");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
