use super::*;
use bruhs_models::{SearchHit, SearchIndex, SearchKind as Kind};
use peel::{TextBuffer, TextSnapshot};
use std::sync::Arc;
mod index;
mod inspected;
mod pool;
pub(crate) use pool::Pool;
mod view;

pub(crate) struct SavedCapture {
    pub(super) path: std::path::PathBuf,
    pub(super) record: bruhs_models::CaptureRecord,
}

const RANK: Key = "workspace-search-rank";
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
    Loaded(Pool),
    Ranked(Arc<[SearchHit]>),
    Query(String),
    Filter(Filter),
    CloseRecord { overview: bool },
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
    pool: Pool,
    pending: bool,
    first: u64,
    hits: Arc<[SearchHit]>,
    rows: Rows,
    selected: Option<inspected::Selected>,
    detail: Option<(Arc<bruhs_models::SearchDocument>, TextSnapshot)>,
}

impl Search {
    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        if self.inspecting() {
            return;
        }
        cx.cancel(READ);
        cx.cancel(RANK);
        *self = Self {
            first: self.first + LIMIT as u64,
            ..Self::default()
        };
    }

    fn visible(&self) -> impl Iterator<Item = &SearchHit> {
        self.hits
            .iter()
            .filter(|hit| self.filter.includes(hit))
            .take(LIMIT)
    }
    fn rank(&mut self, cx: &mut Context<Action>) {
        let results = self.pool.query(
            &self.query,
            usize::MAX,
            RANK,
            |hits| edit(Edit::Ranked(hits)),
            cx,
        );
        self.pending = results.is_none();
        self.hits = results.unwrap_or_default();
        self.select_first(cx);
    }
    fn select_first(&mut self, cx: &mut Context<Action>) {
        self.first += LIMIT as u64;
        self.rows = self.results();
        if self.detail.is_none() && !self.inspecting() && !self.rows.items().is_empty() {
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
        let pool = Pool::start(self, READ, |pool| edit(Edit::Loaded(pool)), cx);
        let search = &mut self.dock.search;
        search.pool = pool;
        search.detail = None;
        search.rank(cx);
        cx.focus(QUERY);
    }

    pub(crate) fn search_cancel(&self) -> Option<Action> {
        (self.dock.page == Page::Search).then(|| edit(Edit::Cancel))
    }

    pub(super) fn search_event(&mut self, cmd: Edit, cx: &mut Context<Action>) {
        if let Edit::CloseRecord { overview } = cmd {
            self.close_record(overview, cx);
            return;
        }
        if (self.dock.page != Page::Search && !self.dock.search.inspecting())
            || (self.dock.open() && !matches!(cmd, Edit::Loaded(_) | Edit::Ranked(_)))
        {
            return;
        }
        let search = &mut self.dock.search;
        match cmd {
            Edit::Refresh => self.open_search(cx),
            Edit::Loaded(pool) if search.pool.loading => {
                search.pool = pool;
                search.rank(cx);
            }
            Edit::Ranked(hits) if search.pending => {
                search.hits = hits;
                search.pending = false;
                search.select_first(cx);
            }
            Edit::Loaded(_) | Edit::Ranked(_) | Edit::CloseRecord { .. } => {}
            Edit::Query(query) => {
                search.query = query;
                search.detail = None;
                search.rank(cx);
            }
            Edit::Filter(filter) => {
                search.filter = filter;
                search.detail = None;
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
                let pool = search.pool.clone();
                let doc = hit.document.clone();
                match self.open_record_hit(hit, &pool, None, cx) {
                    Ok(Some(detail)) => {
                        self.dock.search.detail = Some((doc, detail));
                        cx.focus("search-return");
                    }
                    Ok(None) => {}
                    Err(error) => {
                        cx.announce(&error);
                        cx.focus(QUERY);
                    }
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
    pub(crate) fn open_record_hit(
        &mut self,
        hit: SearchHit,
        pool: &Pool,
        origin: Option<Key>,
        cx: &mut Context<Action>,
    ) -> Result<Option<TextSnapshot>, String> {
        let doc = hit.document;
        let id = &doc.id;
        if cfg!(target_os = "macos")
            && matches!(
                doc.kind,
                Kind::SchedulingLink | Kind::Finance | Kind::Health
            )
        {
            self.inspect_record(doc, pool, origin.is_none(), cx)?;
            return Ok(None);
        }
        let captured = pool.captured(&doc);
        if captured
            .as_ref()
            .is_some_and(|c| self.dock.library.source.as_ref() != Some(&c.path))
        {
            return Err("This workspace changed. Search again to reopen the capture.".into());
        }
        if cfg!(target_os = "macos") && self.can_capture() {
            if let Some(target) = captured {
                self.open_capture_form(origin.unwrap_or(QUERY), Some(target), cx);
                return Ok(None);
            }
        }
        match doc.kind {
            Kind::Thread => {
                let thread = self
                    .active_ids()
                    .find(|&key| key == id)
                    .map(|id| self.threads[id].key)
                    .ok_or("This thread is no longer available.")?;
                self.activate_thread(thread, cx);
            }
            Kind::Task => self.open_task_record(id, cx)?,
            Kind::Project => self.open_project_record(id, cx)?,
            Kind::Event => self.open_event_record(id, cx)?,
            Kind::Meeting => self.open_meeting_result(id, None, cx)?,
            Kind::Transcript => self.open_meeting_result(id, Some(&doc.body), cx)?,
            Kind::MeetingNote => self.open_meeting_record(id, cx)?,
            Kind::Document if captured.is_none() => {
                self.open_library_record(Page::Knowledge, id, cx)?
            }
            Kind::Clip => self.open_saved_record(
                Page::Knowledge,
                bruhs_models::models::ui::KnowledgeKindFilter::Sources,
                id,
                cx,
            )?,
            Kind::Person => self.open_library_record(Page::People, id, cx)?,
            Kind::Conversation if captured.is_none() && self.local_writable() => {
                self.open_local_record(id, cx)?
            }
            _ => {
                let mut text = TextBuffer::default();
                let theme = appearance::theme();
                text.push_styled(&doc.title, theme.heading);
                text.push("\n");
                text.push_styled(&doc.subtitle, theme.secondary);
                text.push("\n\n");
                text.push(&doc.body);
                return Ok(Some(text.snapshot()));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
