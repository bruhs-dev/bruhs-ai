use super::{
    results, Action, Context, Dialog, Event, Item, Key, Menu, Page, Rect, Rows, Sidebar, Target,
};
use crate::dock::search::Pool;
use bruhs_models::{SearchHit, SearchKind};
use peel::{button, column, document, heading, row, TextSnapshot};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

const READ: Key = "palette-index";
const RANK: Key = "palette-rank";
const LIMIT: usize = 20;

#[derive(Clone)]
pub(crate) enum Update {
    Loaded(Pool),
    Ranked(Arc<[SearchHit]>),
    Back,
}

fn update(change: Update) -> Action {
    Action::Navigate(Event::Records(change))
}

pub(super) fn cancel(cx: &mut Context<Action>) {
    cx.cancel(READ);
    cx.cancel(RANK);
}

#[derive(Default)]
pub(super) struct Records {
    pool: Option<Pool>,
    pending: bool,
    hits: Arc<[SearchHit]>,
    detail: Option<(u64, TextSnapshot)>,
}

impl Records {
    pub(super) fn reading(&self) -> bool {
        self.detail.is_some()
    }

    pub(super) fn empty(&self) -> &'static str {
        if self.pending || self.pool.as_ref().is_some_and(|pool| pool.loading) {
            "Searching the workspace…"
        } else if self.pool.as_ref().is_some_and(|pool| pool.failed) {
            "Couldn’t read saved records"
        } else {
            "No results"
        }
    }

    pub(super) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let (_, detail) = self.detail.as_ref()?;
        let width = (bounds.width - 24.).clamp(0., 640.);
        let height = (bounds.height - 48.).clamp(0., 480.);
        let back = update(Update::Back);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([
                row([
                    button("command-record-back", "Back", back.clone()).width(64),
                    heading("command-record-title", "Saved record"),
                    button("command-close", "Close", Action::Navigate(Event::Close)).width(64),
                ])
                .center_items()
                .height(32),
                document("command-record", "Saved record", detail.clone()),
            ])
            .padding(12)
            .gap(8)
            .background(crate::appearance::theme().surface)
            .corner_radius(12),
            dismiss: back,
        })
    }
}

impl Menu {
    pub(super) fn find_records(&mut self, app: &Sidebar, cx: &mut Context<Action>) {
        let needle = self.query.trim();
        if self.page != Page::Commands
            || needle.is_empty()
            || bruhs_models::logic::palette::thread_link_id(needle).is_some()
        {
            cancel(cx);
            return;
        }
        let pool = app
            .menu
            .as_ref()
            .and_then(|menu| menu.records.pool.clone())
            .unwrap_or_else(|| Pool::start(app, READ, |pool| update(Update::Loaded(pool)), cx));
        self.records.pool = Some(pool);
        self.query_records(app, cx);
    }

    fn query_records(&mut self, app: &Sidebar, cx: &mut Context<Action>) {
        let Some(pool) = self.records.pool.as_ref() else {
            return;
        };
        let hits = pool.query(
            &self.query,
            50,
            RANK,
            |hits| update(Update::Ranked(hits)),
            cx,
        );
        self.records.pending = hits.is_none();
        if let Some(hits) = hits {
            self.append_records(app, hits);
        }
    }

    fn append_records(&mut self, app: &Sidebar, hits: Arc<[SearchHit]>) {
        static NEXT: AtomicU64 = AtomicU64::new((1 << 63) | 3);
        let base = self
            .targets
            .iter()
            .position(|t| matches!(t, Target::Record(_)))
            .unwrap_or(self.targets.len());
        let mut rows = self.rows.items()[..base].to_vec();
        let mut targets = self.targets[..base].to_vec();
        let mut seen = 0;
        for (index, hit) in hits.iter().enumerate() {
            let doc = &hit.document;
            if doc.kind == SearchKind::Thread
                && app.threads.get(&doc.id).is_none_or(|thread| {
                    self.targets[..base]
                        .iter()
                        .any(|t| matches!(t, Target::Thread(id) if *id == thread.key))
                })
            {
                continue;
            }
            let old_key = self.targets[base..].iter().position(|target|{
                matches!(target, Target::Record(i) if Arc::ptr_eq(&self.records.hits[*i].document,doc))
            }).map(|n|self.rows.items()[base+n].id);
            let key = old_key.unwrap_or_else(|| NEXT.fetch_add(4, Ordering::Relaxed));
            let mut item = Item::new(key, format!("{}: {}", doc.kind.label(), doc.title));
            if !doc.subtitle.is_empty() {
                item = item.detail(doc.subtitle.as_str());
            }
            if seen == 0 {
                item = item.leading("Records");
            }
            rows.push(item);
            targets.push(Target::Record(index));
            seen += 1;
            if seen == LIMIT {
                break;
            }
        }
        self.records.hits = hits;
        self.targets = targets;
        self.rows = results::grouped(Rows::new(rows).expect("unique record keys"));
    }
}

impl Sidebar {
    pub(super) fn update_records(&mut self, change: Update, cx: &mut Context<Action>) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        let empty = menu.rows.items().is_empty();
        let focus = menu.input();
        let list = menu.list();
        match change {
            Update::Loaded(pool) if menu.records.pool.as_ref().is_some_and(|p| p.loading) => {
                menu.records.pool = Some(pool);
                menu.query_records(self, cx);
            }
            Update::Ranked(hits) if menu.records.pending => {
                menu.records.pending = false;
                menu.append_records(self, hits);
            }
            Update::Back => {
                if let Some((key, _)) = menu.records.detail.take() {
                    cx.focus(focus);
                    if menu.rows.position(key).is_some() {
                        cx.select(list, key);
                    }
                }
            }
            _ => {}
        }
        if !menu.records.reading() {
            if empty {
                if let Some(item) = menu.rows.items().first() {
                    cx.select(list, item.id);
                }
            } else {
                cx.keep_selection(list);
            }
        }
        self.menu = Some(menu);
    }

    pub(super) fn pick_record(
        &mut self,
        mut menu: Menu,
        index: usize,
        key: u64,
        cx: &mut Context<Action>,
    ) {
        let hit = menu.records.hits[index].clone();
        let Some(pool) = menu.records.pool.as_ref() else {
            cancel(cx);
            cx.focus(menu.restore);
            return;
        };
        if self.dock.open() || self.terminal_context() != menu.terminal_context {
            cancel(cx);
            cx.focus(menu.restore);
            return;
        }
        match self.open_record_hit(hit, pool, Some(menu.restore), cx) {
            Ok(None) => cancel(cx),
            Ok(Some(detail)) => {
                menu.records.detail = Some((key, detail));
                self.menu = Some(menu);
                cx.focus("command-record-back");
            }
            Err(error) => {
                cx.announce(&error);
                cx.focus(menu.input());
                self.menu = Some(menu);
            }
        }
    }
}
