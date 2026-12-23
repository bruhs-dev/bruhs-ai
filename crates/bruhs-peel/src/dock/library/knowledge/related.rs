use super::*;
use bruhs_models::{
    backlinks_for,
    logic::knowledge_library::{document_copy, document_preview, source_host},
    KnowledgeLinkKind,
};
use std::collections::HashSet;

const SEARCH_RELATED: Key = "knowledge-related-search";
const RESULTS: Key = "knowledge-related";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Backlinks,
    Documents,
    Sources,
}

#[derive(Clone)]
pub(crate) enum Event {
    Show(Tab),
    Query(String),
    Follow(u64),
}

fn event(event: Event) -> Action {
    change(Edit::Related(event))
}

pub(super) fn button_for(kind: Kind) -> View<Action> {
    button(
        "knowledge-backlinks",
        if kind == Kind::Sources {
            "Cited by"
        } else {
            "Backlinks"
        },
        event(Event::Show(Tab::Backlinks)),
    )
    .width(88)
}

pub(super) struct Origin {
    target: Target,
    query: String,
    kind: Kind,
    documents: usize,
    sources: usize,
}

struct Candidate {
    target: Target,
    title: String,
    summary: String,
}

pub(super) struct Panel {
    title: String,
    source: bool,
    pub(super) tab: Tab,
    pub(super) query: String,
    records: Vec<Candidate>,
    rows: Rows,
    matches: Vec<usize>,
}

impl Panel {
    fn new(data: &Documents, target: &Target, tab: Tab) -> Option<Self> {
        let source = target.kind == Kind::Sources;
        let mut records = Vec::new();
        let mut add = |doc: &KnowledgeDocument| {
            records.push(Candidate {
                target: Target {
                    kind: Kind::Documents,
                    id: doc.id.clone(),
                },
                title: doc.title.clone(),
                summary: document_preview(&doc.body_markdown),
            });
        };
        let title = if source {
            if tab != Tab::Backlinks {
                return None;
            }
            let clip = data.sources.iter().find(|c| c.id == target.id)?;
            for doc in &data.documents {
                if doc.citations.iter().any(|c| c.clip_id == clip.id) {
                    add(doc);
                }
            }
            clip.title.clone()
        } else {
            let doc = data.documents.iter().find(|d| d.id == target.id)?;
            match tab {
                Tab::Backlinks => {
                    let by_id: HashMap<_, _> =
                        data.documents.iter().map(|d| (d.id.as_str(), d)).collect();
                    for link in backlinks_for(&doc.id, &data.documents) {
                        if link.document_id != doc.id {
                            if let Some(incoming) = by_id.get(link.document_id.as_str()) {
                                add(incoming);
                            }
                        }
                    }
                }
                Tab::Documents => {
                    let ids: HashSet<_> = doc
                        .links
                        .iter()
                        .filter(|l| l.kind == KnowledgeLinkKind::Document)
                        .map(|l| l.target_id.as_str())
                        .collect();
                    for other in &data.documents {
                        if other.id != doc.id && ids.contains(other.id.as_str()) {
                            add(other);
                        }
                    }
                }
                Tab::Sources => {
                    let ids: HashSet<_> =
                        doc.citations.iter().map(|c| c.clip_id.as_str()).collect();
                    for clip in &data.sources {
                        if ids.contains(clip.id.as_str()) {
                            records.push(Candidate {
                                target: Target {
                                    kind: Kind::Sources,
                                    id: clip.id.clone(),
                                },
                                title: clip.title.clone(),
                                summary: source_host(&clip.source_url),
                            });
                        }
                    }
                }
            }
            doc.title.clone()
        };
        Some(Self {
            title,
            source,
            tab,
            query: String::new(),
            records,
            rows: Rows::new([]).ok()?,
            matches: Vec::new(),
        })
    }

    fn search(&mut self, query: String, next: &mut u64) {
        let needle = query.trim().to_lowercase();
        self.query = query;
        self.matches.clear();
        let mut items = Vec::new();
        for (index, record) in self.records.iter().enumerate() {
            if needle.is_empty() || record.title.to_lowercase().contains(&needle) {
                self.matches.push(index);
                items.push(Item::new(*next, record.title.as_str()).detail(record.summary.as_str()));
                *next += 1;
            }
        }
        self.rows = Rows::new(items).expect("distinct related record identifiers");
    }

    pub(super) fn view(&self) -> View<Action> {
        let mut parts = vec![row([
            button("knowledge-back", "Back", change(Edit::Back)).width(72),
            heading("knowledge-related-title", &self.title),
        ])
        .height(32)
        .center_items()];
        if !self.source {
            parts.push(
                appearance::controls().segmented(
                    "knowledge-related-kind",
                    appearance::theme().window,
                    [
                        ("knowledge-incoming", "Backlinks", Tab::Backlinks),
                        ("knowledge-linked-documents", "Documents", Tab::Documents),
                        ("knowledge-linked-sources", "Sources", Tab::Sources),
                    ]
                    .map(|(key, title, tab)| {
                        (key, title, event(Event::Show(tab)), self.tab == tab)
                    }),
                ),
            );
        }
        let (name, empty) = match self.tab {
            Tab::Backlinks if self.source => ("Cited by", "No documents cite this source yet."),
            Tab::Backlinks => ("Backlinks", document_copy::NO_BACKLINKS),
            Tab::Documents => ("Linked documents", "No linked documents."),
            Tab::Sources => ("Cited sources", "No cited sources."),
        };
        parts.push(
            label(
                "knowledge-related-count",
                format!("{name} ({})", self.matches.len()),
            )
            .height(22),
        );
        parts.push(
            input(SEARCH_RELATED, "Filter by title", &self.query, |q| {
                event(Event::Query(q))
            })
            .navigates(RESULTS)
            .height(34),
        );
        if self.matches.is_empty() {
            parts.push(
                label(
                    "knowledge-related-empty",
                    if self.query.trim().is_empty() {
                        empty
                    } else {
                        "No matching titles."
                    },
                )
                .height(34),
            );
            parts.push(spacer());
        } else {
            parts.push(list_box(RESULTS, name, self.rows.clone(), |id| {
                event(Event::Follow(id))
            }));
        }
        column(parts).gap(8)
    }
}

impl State {
    pub(super) fn show_related(&mut self, tab: Tab, query: String, cx: &mut Context<Action>) {
        let (Some(Content::Knowledge(data)), Some(detail)) = (self.data.as_deref(), &self.detail)
        else {
            return;
        };
        if let Some(mut panel) = Panel::new(data, &detail.target, tab) {
            panel.search(query, &mut self.next);
            self.related = Some(panel);
            cx.focus(SEARCH_RELATED);
        }
    }

    pub(super) fn leave_related(&mut self) {
        self.related = None;
        self.trail.clear();
    }

    pub(super) fn return_to_origin(&mut self, cx: &mut Context<Action>) {
        let Some(content) = self.content() else {
            return;
        };
        while let Some(origin) = self.trail.pop() {
            self.query = origin.query;
            self.kind = origin.kind;
            self.documents.page = origin.documents;
            self.sources.page = origin.sources;
            self.select_content(content.clone(), Some(origin.target), cx);
            if self.detail.is_some() {
                break;
            }
        }
    }

    pub(super) fn related_event(&mut self, edit: Event, cx: &mut Context<Action>) {
        match edit {
            Event::Show(tab) => self.show_related(tab, String::new(), cx),
            Event::Query(q) => {
                if let Some(panel) = &mut self.related {
                    panel.search(q, &mut self.next);
                }
            }
            Event::Follow(id) => {
                let (Some(content), Some(detail), Some(panel)) =
                    (self.content(), &self.detail, &self.related)
                else {
                    return;
                };
                let Some(index) = panel.rows.position(id) else {
                    return;
                };
                let target = panel.records[panel.matches[index]].target.clone();
                if self.trail.len() == 64 {
                    self.trail.remove(0);
                }
                self.trail.push(Origin {
                    target: detail.target.clone(),
                    query: self.query.clone(),
                    kind: self.kind,
                    documents: self.documents.page,
                    sources: self.sources.page,
                });
                self.select_saved(content, target, cx);
            }
        }
    }
}
