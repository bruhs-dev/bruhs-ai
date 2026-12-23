use super::*;
use crate::projects::Project as Folder;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct CheckoutList {
    #[serde(skip_serializing)]
    pub mode: Option<String>,
    #[serde(skip_serializing)]
    pub titles: std::collections::HashMap<String, String>,
    #[serde(skip_serializing)]
    pub grouping: crate::folds::Grouping,
    pub entries: Vec<Checkout>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Checkout {
    pub project_id: String,
    pub path: String,
    pub name: String,
    pub created: i64,
    pub last_message: Option<i64>,
}

impl CheckoutList {
    pub(crate) fn ranks(&self) -> std::collections::HashMap<&str, usize> {
        let mut order: Vec<_> = self.entries.iter().collect();
        match self.mode.as_deref() {
            Some("manual") => {}
            Some("created") => order.sort_by_key(|e| std::cmp::Reverse(e.created)),
            _ => order.sort_by_key(|e| std::cmp::Reverse((e.last_message, e.created))),
        }
        order
            .iter()
            .enumerate()
            .map(|(rank, entry)| (entry.path.as_str(), rank))
            .collect()
    }

    pub fn restore<'a>(
        &mut self,
        folders: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> std::io::Result<()> {
        use sha2::{Digest, Sha256};
        use std::collections::HashSet;
        let mut paths = HashSet::new();
        for entry in &self.entries {
            if !paths.insert(entry.path.clone()) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Duplicate checkout path",
                ));
            }
        }
        for (path, name) in folders {
            if !path.is_empty() && !name.is_empty() && paths.insert(path.to_owned()) {
                self.entries.push(Checkout {
                    path: path.to_owned(),
                    name: name.to_owned(),
                    ..Default::default()
                });
            }
        }
        let mut ids = HashSet::new();
        for entry in &mut self.entries {
            if entry.project_id.is_empty() {
                entry.project_id = format!("checkout-{:x}", Sha256::digest(entry.path.as_bytes()));
            }
            if !ids.insert(&entry.project_id) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Duplicate checkout ID",
                ));
            }
        }
        Ok(())
    }
}

impl Board {
    pub(crate) fn checkout_preferences(&mut self) -> &mut CheckoutList {
        Arc::make_mut(&mut self.projects.checkouts)
    }
    pub(crate) fn checkout_title(&self, path: &str) -> Option<&str> {
        self.projects.checkouts.titles.get(path).map(String::as_str)
    }
    pub fn checkouts(&self) -> Arc<CheckoutList> {
        self.projects.checkouts.clone()
    }
    pub(super) fn folder_for(&self, id: Option<&str>) -> Option<Folder> {
        let id = id?;
        self.projects
            .checkouts
            .entries
            .iter()
            .find(|e| e.project_id == id)
            .map(|e| Folder {
                name: e.name.clone(),
                path: e.path.clone(),
            })
    }
}

impl Sidebar {
    pub(crate) fn choose_task_folder(&mut self, index: Option<usize>, cx: &mut Context<Action>) {
        let b = &mut self.dock.board;
        let selected = if let Some(index) = index {
            let Some(folder) = self.projects.get(index).filter(|p| !p.path.is_empty()) else {
                return;
            };
            let id = if let Some(entry) = b
                .projects
                .checkouts
                .entries
                .iter()
                .find(|e| e.path == folder.path && !e.project_id.is_empty())
            {
                if let Some(copy) = &mut self.workspace_copy {
                    copy.add_checkout(entry.clone());
                }
                entry.project_id.clone()
            } else {
                let entry = Checkout {
                    project_id: Uuid::new_v4().to_string(),
                    path: folder.path.clone(),
                    name: folder.name.clone(),
                    created: EpochMs::now().as_millis(),
                    last_message: None,
                };
                let id = entry.project_id.clone();
                if let Some(copy) = &mut self.workspace_copy {
                    copy.add_checkout(entry.clone());
                }
                b.projects.linked_ids.insert(id.clone());
                Arc::make_mut(&mut b.projects.checkouts).entries.push(entry);
                id
            };
            if !b.projects.records.iter().any(|p| p.id == id) {
                let project = Project {
                    id: id.clone(),
                    name: folder.name.clone(),
                };
                let records = Arc::make_mut(&mut b.projects.records);
                if let Some(copy) = &mut self.workspace_copy {
                    copy.add_task_project(records.len(), project.clone());
                }
                records.push(project);
                b.projects.refresh(&b.items);
            }
            if let Some(copy) = &mut self.workspace_copy {
                copy.remember_folder(folder.clone());
            }
            Some(id)
        } else {
            None
        };
        if b.projects.selected != selected {
            b.selected = None;
        }
        b.projects.selected = selected;
        b.view = Filter::All;
        b.filter.clear();
        b.refresh();
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_task_project(
                b.projects.selected.clone(),
                b.folder_for(b.projects.selected.as_deref()),
                cx,
            );
        }
        self.close_picker(cx);
        self.dock.board.close_picker(cx);
        self.schedule_checkpoint(cx, false);
    }
}
