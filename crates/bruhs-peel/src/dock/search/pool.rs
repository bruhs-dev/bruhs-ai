use super::{index, Action, Context, Key, SearchHit, SearchIndex, Sidebar};
use bruhs_models::{SearchDocument as Record, SearchKind};
use std::sync::Arc;

pub(super) fn large(docs: &[Record], messages: usize) -> bool {
    docs.len() > 1024
        || messages
            + docs
                .iter()
                .map(|d| d.title.len() + d.subtitle.len() + d.body.len())
                .sum::<usize>()
            > 256 * 1024
}

pub(super) struct Projection {
    docs: Vec<Record>,
    messages: Vec<Vec<Arc<crate::snapshot::StoredMessage>>>,
    large: bool,
}

impl Projection {
    pub(super) fn new(app: &Sidebar) -> Self {
        let mut docs = Vec::new();
        let mut messages = Vec::new();
        let mut bytes = 0;
        for id in app.active_ids() {
            let thread = &app.threads[id];
            let mut context = thread.reply.branch().unwrap_or_default().to_owned();
            if let Some(p) = thread.project {
                context.push('\n');
                context.push_str(&app.projects[p].path);
            }
            docs.push(Record::new(
                id,
                SearchKind::Thread,
                &thread.title,
                app.project_name(thread),
                context,
                thread.updated_at_ms,
            ));
            let bodies = thread.reply.search_messages();
            bytes += bodies.iter().map(|m| m.content.len()).sum::<usize>();
            messages.push(bodies);
        }
        docs.extend(index::records_in_memory(app));
        Self {
            large: large(&docs, bytes),
            docs,
            messages,
        }
    }

    pub(super) fn build(mut self) -> SearchIndex {
        for (doc, items) in self.docs.iter_mut().zip(self.messages) {
            doc.body
                .reserve(items.iter().map(|m| 1 + m.content.len()).sum());
            for message in items {
                doc.body.push('\n');
                doc.body.push_str(&message.content);
            }
        }
        SearchIndex::new(self.docs)
    }
}

#[derive(Default, Clone)]
pub(crate) struct Pool {
    local: Arc<SearchIndex>,
    saved: Arc<index::Catalog>,
    pub(crate) loading: bool,
    pub(crate) failed: bool,
    large: bool,
}

impl Pool {
    pub(crate) fn start(
        app: &Sidebar,
        key: Key,
        loaded: fn(Self) -> Action,
        cx: &mut Context<Action>,
    ) -> Self {
        cx.cancel(key);
        let path = app.dock.library.source.clone();
        let data = Projection::new(app);
        let mut pool = Self::default();
        let deferred = if data.large {
            Some(data)
        } else {
            pool.local = Arc::new(data.build());
            None
        };
        if path.is_some() || deferred.is_some() {
            let mut ready = pool.clone();
            pool.loading = true;
            cx.latest(key, move || {
                if let Some(data) = deferred {
                    ready.local = Arc::new(data.build());
                    ready.large = true;
                }
                if let Some(path) = path {
                    match index::read(&path) {
                        Ok(saved) => ready.saved = Arc::new(saved),
                        Err(()) => ready.failed = true,
                    }
                }
                loaded(ready)
            });
        }
        pool
    }

    pub(super) fn source(&self) -> &std::path::Path {
        &self.saved.source
    }

    pub(super) fn captured(&self, doc: &Record) -> Option<super::SavedCapture> {
        let kind = match doc.kind {
            SearchKind::Document => bruhs_models::CaptureKind::Note,
            SearchKind::Conversation => bruhs_models::CaptureKind::MessageDraft,
            _ => return None,
        };
        let created = *self.saved.captures.get(&(doc.kind, doc.id.clone()))?;
        Some(super::SavedCapture {
            path: self.saved.source.clone(),
            record: bruhs_models::CaptureRecord {
                id: doc.id.clone(),
                kind,
                title: doc.title.clone(),
                body: doc.body.clone(),
                target_id: None,
                created_at_ms: created,
                updated_at_ms: doc.updated_at_ms,
            },
        })
    }

    pub(super) fn len(&self) -> usize {
        self.local.len() + self.saved.index.len()
    }

    fn hits(&self, query: &str, limit: usize) -> Arc<[SearchHit]> {
        let mut hits = self.local.search(query, limit);
        hits.extend(self.saved.index.search(query, limit));
        hits.sort_by_key(|hit| std::cmp::Reverse((hit.score, hit.document.updated_at_ms)));
        hits.truncate(limit);
        hits.into()
    }

    pub(crate) fn query(
        &self,
        query: &str,
        limit: usize,
        key: Key,
        ranked: fn(Arc<[SearchHit]>) -> Action,
        cx: &mut Context<Action>,
    ) -> Option<Arc<[SearchHit]>> {
        cx.cancel(key);
        let query = query.trim();
        if query.is_empty() {
            return Some(Arc::default());
        }
        if !self.large && !self.saved.large {
            return Some(self.hits(query, limit));
        }
        let pool = self.clone();
        let query = query.to_owned();
        cx.latest(key, move || ranked(pool.hits(&query, limit)));
        None
    }
}
