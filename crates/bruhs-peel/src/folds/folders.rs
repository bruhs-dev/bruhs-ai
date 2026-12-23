use super::{Action, Context, Entry, Sidebar};
use crate::{panel::Repository, Thread};
use bruhs_models::logic::app_link::PromptRepository;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Separate,
    RepositoryPath,
    #[default]
    #[serde(other)]
    Repository,
}

#[derive(Default, Clone, Deserialize)]
#[serde(default)]
pub(crate) struct Grouping {
    mode: Mode,
    pub(crate) overrides: HashMap<String, Mode>,
}

impl Grouping {
    pub(crate) fn mode(&self, path: &str) -> Mode {
        self.overrides.get(path).copied().unwrap_or(self.mode)
    }

    pub(crate) fn separate(&self, path: &str) -> bool {
        self.mode(path) == Mode::Separate
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Folders {
    pub(crate) enabled: bool,
    pub(crate) two_lines: bool,
    pub(crate) collapsed: Arc<BTreeSet<String>>,
    #[serde(skip)]
    identities: HashMap<String, Identity>,
    #[serde(skip)]
    headers: HashMap<String, u64>,
}

struct Identity {
    key: String,
    label: String,
    repository: Option<PromptRepository>,
}

impl Folders {
    pub(crate) fn prompt_repository(&self, thread: &Thread) -> Option<&PromptRepository> {
        if !self.enabled || thread.project.is_none() {
            return None;
        }
        self.identities.get(path(thread))?.repository.as_ref()
    }

    fn group<'a>(&'a self, path: &'a str) -> &'a str {
        self.identities
            .get(path)
            .map_or(path, |identity| &identity.key)
    }

    fn register(&mut self, path: &str) {
        let key = self.group(path);
        if !self.headers.contains_key(key) {
            let id = super::SETTLED - 1 - self.headers.len() as u64;
            self.headers.insert(key.to_owned(), id);
        }
    }

    pub(crate) fn update(
        &mut self,
        grouping: &Grouping,
        path: &str,
        repo: Option<&Repository>,
    ) -> bool {
        let mode = grouping.mode(path);
        let Some(repo) = repo.filter(|_| mode != Mode::Separate) else {
            return self.identities.remove(path).is_some();
        };
        let relative = if mode == Mode::RepositoryPath {
            repo.relative_path.as_str()
        } else {
            ""
        };
        let key = format!(
            "repo:{}:{}{}",
            repo.repository.len(),
            repo.repository,
            relative
        );
        let label = if relative.is_empty() {
            repo.label.clone()
        } else {
            format!("{}/{relative}", repo.label)
        };
        if self
            .identities
            .get(path)
            .is_some_and(|old| old.key == key && old.label == label)
        {
            return false;
        }
        let repository = PromptRepository::from_remote_identity(&repo.repository);
        self.identities.insert(
            path.into(),
            Identity {
                key,
                label,
                repository,
            },
        );
        true
    }
}

fn path(thread: &Thread) -> &str {
    if thread.project.is_some() {
        thread.reply.settings_path()
    } else {
        ""
    }
}

impl Sidebar {
    pub(crate) fn register_folders(&mut self) {
        if self.folders.enabled {
            self.folders.register("");
            for project in &self.projects {
                self.folders.register(&project.path);
            }
        }
    }

    pub(crate) fn in_sidebar_scope(&self, thread: &Thread) -> bool {
        self.scope.is_empty()
            || thread.project.is_some_and(|index| {
                self.scope.contains(&index)
                    || (self.folders.enabled
                        && self.scope.iter().any(|&other| {
                            self.projects.get(other).is_some_and(|project| {
                                self.folders.group(&project.path)
                                    == self.folders.group(path(thread))
                            })
                        }))
            })
    }

    pub(crate) fn folder_entries<'a>(
        &'a self,
        ids: impl Iterator<Item = &'a String>,
    ) -> Vec<Entry<'a>> {
        if !self.folders.enabled {
            return ids.map(Entry::Thread).collect();
        }
        let projects = self.dock.board.checkouts();
        let mut order: Vec<_> = projects.entries.iter().collect();
        match projects.mode.as_deref() {
            Some("manual") => {}
            Some("created") => order.sort_by_key(|e| std::cmp::Reverse(e.created)),
            _ => order.sort_by_key(|e| std::cmp::Reverse((e.last_message, e.created))),
        }
        let ranks: HashMap<_, _> = order
            .iter()
            .enumerate()
            .map(|(rank, entry)| (entry.path.as_str(), rank))
            .collect();
        let rank = |id: &String| {
            ranks
                .get(path(&self.threads[id]))
                .copied()
                .unwrap_or(usize::MAX)
        };
        let mut groups = BTreeMap::new();
        for id in ids {
            let group = self.folders.group(path(&self.threads[id]));
            groups.entry(group).or_insert_with(Vec::new).push(id);
        }
        let mut ordered: Vec<_> = groups
            .into_iter()
            .map(|(group, ids)| {
                let first = *ids
                    .iter()
                    .min_by_key(|id| rank(id))
                    .expect("nonempty folder");
                (group, first, ids)
            })
            .collect();
        ordered.sort_by_key(|(_, first, _)| rank(first));
        let mut entries = Vec::new();
        for (group, first, ids) in ordered {
            let t = &self.threads[first];
            let root = path(t);
            let merged = ids.iter().any(|id| path(&self.threads[*id]) != root);
            let label = ids
                .iter()
                .filter_map(|id| {
                    projects
                        .titles
                        .get(path(&self.threads[*id]))
                        .map(|title| (rank(id), title.as_str()))
                })
                .min_by_key(|(rank, _)| *rank)
                .map(|(_, title)| title)
                .or_else(|| {
                    self.folders
                        .identities
                        .get(root)
                        .filter(|_| merged)
                        .map(|r| r.label.as_str())
                })
                .unwrap_or_else(|| {
                    if t.project.is_none() {
                        "No project"
                    } else {
                        self.project_name(t)
                    }
                });
            let open = !self.query.trim().is_empty() || !self.folders.collapsed.contains(group);
            entries.push(Entry::Folder {
                key: self.folders.headers[group],
                label: label.into(),
                checkout: root,
                count: ids.len(),
                open,
            });
            if open {
                entries.extend(ids.into_iter().map(Entry::Grouped));
            }
        }
        entries
    }

    fn save_folders(&mut self, cx: &mut Context<Action>) {
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_folders(self.folders.collapsed.clone(), cx);
        }
        self.schedule_checkpoint(cx, false);
    }

    pub(crate) fn toggle_folder(&mut self, key: u64, cx: &mut Context<Action>) {
        if !self.folders.enabled
            || !self.query.trim().is_empty()
            || self.rows.position(key).is_none()
        {
            return;
        }
        let Some((group, _)) = self.folders.headers.iter().find(|(_, id)| **id == key) else {
            return;
        };
        let collapsed = Arc::make_mut(&mut self.folders.collapsed);
        if !collapsed.remove(group) {
            collapsed.insert(group.clone());
        }
        self.save_folders(cx);
        self.refresh();
        cx.keep_selection("threads");
    }

    pub(super) fn reveal_folder(&mut self, id: &str, cx: &mut Context<Action>) -> bool {
        if !self.folders.enabled
            || self.folders.collapsed.is_empty()
            || !self.groups.active.iter().any(|t| t == id)
        {
            return false;
        }
        let group = self.folders.group(path(&self.threads[id]));
        if !self.folders.collapsed.contains(group) {
            return false;
        }
        let group = group.to_owned();
        Arc::make_mut(&mut self.folders.collapsed).remove(&group);
        self.save_folders(cx);
        true
    }
}
