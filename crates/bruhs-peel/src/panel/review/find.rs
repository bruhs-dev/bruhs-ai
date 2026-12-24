use super::{Action, Changes, Panel};
use bruhs_models::logic::find::{cycle, CompiledNeedle};
use peel::{Context, Key};
use std::ops::Range;

#[derive(Clone)]
pub(crate) enum Find {
    Open(Key),
    Query(String),
    Step(bool),
    Close,
}

struct Hit {
    file: u64,
    text: Option<Range<usize>>,
}

#[derive(Default)]
pub(in crate::panel) struct Search {
    origin: Option<Key>,
    pub(in crate::panel) query: String,
    hits: Vec<Hit>,
    index: usize,
}

impl Search {
    pub(super) fn reset(&mut self, keep: bool) {
        if keep {
            self.hits.clear();
            self.index = 0;
        } else {
            *self = Self::default();
        }
    }

    pub(in crate::panel) fn open(&self) -> bool {
        self.origin.is_some()
    }

    pub(in crate::panel) fn count(&self) -> String {
        if self.query.is_empty() {
            String::new()
        } else if self.hits.is_empty() {
            "No matches".into()
        } else {
            format!("{} of {}", self.index + 1, self.hits.len())
        }
    }

    fn current(&self) -> Option<&Hit> {
        self.hits.get(self.index)
    }

    pub(in crate::panel) fn path_hit(&self) -> Option<u64> {
        self.current()
            .filter(|hit| hit.text.is_none())
            .map(|hit| hit.file)
    }

    fn file(&self) -> Option<u64> {
        self.current().map(|hit| hit.file)
    }
}

impl Changes {
    pub(super) fn remap_search(&mut self) {
        let index = self.find.index;
        self.search();
        self.find.index = index.min(self.find.hits.len().saturating_sub(1));
    }

    pub(super) fn search(&mut self) {
        self.find.reset(true);
        if !self.find.open() {
            return;
        }
        let Some(needle) = CompiledNeedle::new(&self.find.query) else {
            return;
        };
        let mut hits = Vec::new();
        for (id, file) in self.files() {
            needle.find_in(&file.path, |_, _| {
                hits.push(Hit {
                    file: id,
                    text: None,
                })
            });
            let mut offset = 0;
            let content = self.content(id, file);
            let mut right = content.pairs.iter().map(|i| i + 1).peekable();
            for (i, (line, columns)) in content
                .body
                .split_inclusive('\n')
                .zip(&content.columns)
                .enumerate()
            {
                let repeated =
                    right.next_if_eq(&i).is_some() && columns.iter().all(Option::is_some);
                if !repeated && *columns != [None, None] {
                    if let Some(source) = line
                        .trim_end_matches(['\r', '\n'])
                        .strip_prefix(['+', '-', ' '])
                    {
                        needle.find_in(source, |start, end| {
                            hits.push(Hit {
                                file: id,
                                text: Some(offset + 1 + start..offset + 1 + end),
                            })
                        });
                    }
                }
                offset += line.chars().count();
            }
        }
        self.find.hits = hits;
    }

    pub(in crate::panel) fn match_range(&self) -> Option<Range<usize>> {
        let hit = self.find.current()?;
        let local = hit.text.as_ref()?;
        let index = self
            .offsets
            .binary_search_by_key(&hit.file, |&(id, _)| id)
            .ok()?;
        let start = self.offsets[index].1;
        Some(start + local.start..start + local.end)
    }
}

impl Panel {
    pub(super) fn expand_match(&mut self) -> bool {
        let Some(id) = self.changes.find.file() else {
            return false;
        };
        let Some((path, _)) = self.changes.target(id) else {
            return false;
        };
        if !self.folded(path) {
            return false;
        }
        self.fold(path.to_owned(), false);
        true
    }

    pub(in crate::panel) fn find(&mut self, action: Find, cx: &mut Context<Action>) {
        if !self.open || self.active != crate::panel::Tool::Diff {
            return;
        }
        let find = &mut self.changes.find;
        match action {
            Find::Open(key) => {
                find.origin.get_or_insert(key);
                self.changes.remap_search();
                cx.focus("panel-find");
            }
            _ if !find.open() => return,
            Find::Query(query) => {
                find.query = query;
                self.changes.search();
            }
            Find::Step(forward) => {
                find.index = cycle(find.hits.len(), find.index, forward);
                cx.focus("panel-find");
            }
            Find::Close => {
                let origin = find.origin.take();
                find.reset(true);
                cx.focus(match origin {
                    Some("panel-content") if self.document.is_some() => "panel-content",
                    Some("panel-review") if !self.rows.items().is_empty() => "panel-review",
                    _ => "panel-scope",
                });
                return;
            }
        }
        if self.expand_match() {
            self.render_patch();
        }
    }
}
