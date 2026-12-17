use super::*;
use bruhs_models::{
    logic::{knowledge_library::source_host, record_picker::RecordIndex},
    KnowledgeCitation, KnowledgeLink, KnowledgeLinkKind,
};
use peel::input;
use std::collections::{hash_map::Entry, HashMap, HashSet};

#[cfg(test)]
mod tests;

pub(super) const FIRST: Key = "citation-search";
const SOURCES: Key = "citation-sources";
const CITED: Key = "citation-cited";

#[derive(Clone)]
pub(crate) enum Field {
    Search(String),
    Add(u64),
    Remove(u64),
}

fn field(event: Field) -> Action {
    command(Command::Citations(event))
}

enum Records {
    Sources {
        ids: Vec<String>,
        selected: Vec<KnowledgeCitation>,
    },
    Links {
        candidates: Vec<KnowledgeLink>,
        selected: Vec<KnowledgeLink>,
    },
}

pub(super) struct Panel {
    document: Arc<KnowledgeDocument>,
    records: Records,
    items: Vec<Item>,
    active: Vec<bool>,
    index: RecordIndex,
    query: String,
    matches: Vec<usize>,
    original_order: Vec<usize>,
    additions: Vec<usize>,
    available: Rows,
    cited: Rows,
}

impl Panel {
    pub(super) fn new(document: Arc<KnowledgeDocument>, data: Arc<Content>) -> Self {
        let mut positions = HashMap::new();
        let mut items = Vec::new();
        let mut ids = Vec::new();
        if let Content::Knowledge(data) = data.as_ref() {
            for clip in &data.sources {
                let Entry::Vacant(entry) = positions.entry(clip.id.as_str()) else {
                    continue;
                };
                let position = items.len();
                entry.insert(position);
                ids.push(clip.id.clone());
                items.push(
                    Item::new(position as u64, clip.title.as_str())
                        .detail(source_host(&clip.source_url))
                        .trailing("Add"),
                );
            }
        }
        let mut original_order = Vec::with_capacity(document.citations.len());
        for citation in &document.citations {
            let position = *positions
                .entry(citation.clip_id.as_str())
                .or_insert_with(|| {
                    let position = items.len();
                    ids.push(citation.clip_id.clone());
                    items.push(
                        Item::new(
                            position as u64,
                            format!("Missing source · {}", citation.clip_id),
                        )
                        .trailing("Restore"),
                    );
                    position
                });
            original_order.push(position);
        }
        Self::build(
            document,
            Records::Sources {
                ids,
                selected: Vec::new(),
            },
            items,
            original_order,
        )
    }

    pub(super) fn for_links(
        document: Arc<KnowledgeDocument>,
        mut links: Vec<KnowledgeLink>,
    ) -> Self {
        let mut positions = HashMap::new();
        links.retain(|link| {
            if link.kind == KnowledgeLinkKind::Document && link.target_id == document.id {
                return false;
            }
            let position = positions.len();
            let Entry::Vacant(entry) = positions.entry((link.kind, link.target_id.clone())) else {
                return false;
            };
            entry.insert(position);
            true
        });
        let available = links.len();
        let mut original_order = Vec::with_capacity(document.links.len());
        for link in &document.links {
            let position = *positions
                .entry((link.kind, link.target_id.clone()))
                .or_insert_with(|| {
                    let position = links.len();
                    links.push(link.clone());
                    position
                });
            original_order.push(position);
        }
        let items = links
            .iter()
            .enumerate()
            .map(|(i, link)| {
                let item = Item::new(i as u64, link.label.as_str());
                if i < available {
                    item.detail(link.kind.label()).trailing("Connect")
                } else {
                    item.detail(format!("{} · Unavailable", link.kind.label()))
                        .trailing("Restore")
                }
            })
            .collect();
        Self::build(
            document,
            Records::Links {
                candidates: links,
                selected: Vec::new(),
            },
            items,
            original_order,
        )
    }

    fn build(
        document: Arc<KnowledgeDocument>,
        records: Records,
        items: Vec<Item>,
        original_order: Vec<usize>,
    ) -> Self {
        let index = RecordIndex::new(items.iter().enumerate().map(|(i, item)| {
            let group = match &records {
                Records::Sources { .. } => "Sources",
                Records::Links { candidates, .. } => candidates[i].kind.label(),
            };
            (item.label.as_ref(), Some(group))
        }));
        let mut active = vec![false; items.len()];
        for &i in &original_order {
            active[i] = true;
        }
        let mut panel = Self {
            active,
            document,
            records,
            matches: (0..items.len()).collect(),
            items,
            index,
            query: String::new(),
            original_order,
            additions: Vec::new(),
            available: Rows::default(),
            cited: Rows::default(),
        };
        panel.refresh();
        panel
    }

    pub(super) fn original(&self) -> &Arc<KnowledgeDocument> {
        &self.document
    }

    pub(super) fn citations(&self) -> &[KnowledgeCitation] {
        match &self.records {
            Records::Sources { selected, .. } => selected,
            Records::Links { .. } => &self.document.citations,
        }
    }

    pub(super) fn links(&self) -> Option<&[KnowledgeLink]> {
        match &self.records {
            Records::Sources { .. } => None,
            Records::Links { selected, .. } => Some(selected),
        }
    }

    pub(super) fn dirty(&self) -> bool {
        match &self.records {
            Records::Sources { selected, .. } => selected != &self.document.citations,
            Records::Links { selected, .. } => selected != &self.document.links,
        }
    }

    fn filter(&mut self) {
        self.available = Rows::new(
            self.matches
                .iter()
                .filter(|&&i| !self.active[i])
                .map(|&i| self.items[i].clone()),
        )
        .expect("unique record positions");
    }

    fn refresh(&mut self) {
        match &mut self.records {
            Records::Sources { selected, .. } => selected.clear(),
            Records::Links { selected, .. } => selected.clear(),
        }
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for (ordinal, &i) in self.original_order.iter().enumerate() {
            if !self.active[i] {
                continue;
            }
            let mut item = self.items[i].clone().trailing("Remove");
            match &mut self.records {
                Records::Sources { selected, .. } => {
                    let citation = &self.document.citations[ordinal];
                    selected.push(citation.clone());
                    let detail = [citation.locator.trim(), citation.note.trim()]
                        .into_iter()
                        .filter(|value| !value.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    if !detail.is_empty() {
                        item = item.detail(detail);
                    }
                }
                Records::Links { selected, .. } => {
                    let link = &self.document.links[ordinal];
                    selected.push(link.clone());
                    item.label = link.label.as_str().into();
                }
            }
            if seen.insert(i) {
                items.push(item);
            }
        }
        for &i in &self.additions {
            match &mut self.records {
                Records::Sources { ids, selected } => selected.push(KnowledgeCitation {
                    clip_id: ids[i].clone(),
                    locator: String::new(),
                    note: String::new(),
                }),
                Records::Links {
                    candidates,
                    selected,
                } => selected.push(candidates[i].clone()),
            }
            items.push(self.items[i].clone().trailing("Remove"));
        }
        self.cited = Rows::new(items).expect("one row per connected record");
        self.filter();
    }

    pub(super) fn update(&mut self, event: Field, cx: &mut Context<Action>) {
        match event {
            Field::Search(query) => {
                self.query = query;
                self.matches = self.index.matching(&self.query);
                self.filter();
                if let Some(first) = self.available.items().first() {
                    cx.select(SOURCES, first.id);
                }
                if self.query.is_empty() {
                    cx.focus(FIRST);
                }
            }
            Field::Add(id) => {
                if self.available.position(id).is_none() {
                    return;
                }
                let i = usize::try_from(id).expect("source row was built from a position");
                self.active[i] = true;
                if !self.original_order.contains(&i) {
                    self.additions.push(i);
                }
                self.refresh();
                cx.focus(FIRST);
            }
            Field::Remove(id) => {
                let Some(position) = self.cited.position(id) else {
                    return;
                };
                let i = usize::try_from(id).expect("citation row was built from a position");
                self.active[i] = false;
                self.additions.retain(|&index| index != i);
                self.refresh();
                let items = self.cited.items();
                if let Some(next) = items.get(position).or_else(|| items.last()) {
                    cx.select(CITED, next.id);
                    cx.focus(CITED);
                } else {
                    cx.focus(FIRST);
                }
            }
        }
    }

    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        let wording = |citation: &'static str, link: &'static str| {
            if self.links().is_some() {
                link
            } else {
                citation
            }
        };
        let mut search = input(
            FIRST,
            wording("Search sources", "Search records"),
            &self.query,
            |query| field(Field::Search(query)),
        )
        .height(32);
        let available = if self.available.items().is_empty() {
            let message = if self.items.is_empty() {
                wording("No saved sources", "No saved records")
            } else if self.query.trim().is_empty() {
                wording("All sources cited", "All records linked")
            } else {
                wording("No matching sources to add", "No matching records to link")
            };
            label("citation-empty", message).fill_height()
        } else {
            search = search.navigates(SOURCES);
            list_box(
                SOURCES,
                wording("Add a citation", "Connect a record"),
                self.available.clone(),
                |id| field(Field::Add(id)),
            )
        };
        if !self.query.is_empty() {
            let clear = field(Field::Search(String::new()));
            search = row([
                search.on_cancel(clear.clone()),
                button("citation-clear", "Clear", clear).width(62),
            ])
            .gap(6)
            .height(32);
        }
        let count = label(
            "citation-count",
            match self.links() {
                Some(links) => format!("Linked ({})", links.len()),
                None => format!("Cited ({})", self.citations().len()),
            },
        )
        .control_style(ControlStyle {
            text: appearance::small_label(),
            ..Default::default()
        })
        .height(22);
        let cited = if self.cited.items().is_empty() {
            label("citation-none", wording("No citations yet", "No links yet")).fill_height()
        } else {
            list_box(
                CITED,
                wording("Remove a citation", "Remove a link"),
                self.cited.clone(),
                |id| field(Field::Remove(id)),
            )
        };
        if width >= 540. {
            row([
                column([search, available]).gap(8),
                column([count.height(32), cited]).gap(8),
            ])
            .gap(12)
        } else {
            column([search, available, count, cited]).gap(if height < 240. { 6 } else { 10 })
        }
    }
}
