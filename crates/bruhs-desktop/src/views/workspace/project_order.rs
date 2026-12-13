//! Folder identities for the project picker, palette and manual ordering.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Order {
    Created,
    Manual,
    #[serde(other)]
    #[default]
    LastMessage,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Entry {
    // A task can be copied into a prompt. Its identity should not reveal a local path.
    #[serde(default)]
    project_id: String,
    path: String,
    name: String,
    created: i64,
    last_message: Option<i64>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ProjectList {
    mode: Order,
    #[serde(skip_serializing_if = "project_grouping::Preferences::is_default")]
    pub(super) grouping: project_grouping::Preferences,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    titles: BTreeMap<String, String>,
    entries: Vec<Entry>,
}

impl ProjectList {
    pub(super) fn project_path(&self, id: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.project_id == id)
            .map(|entry| entry.path.as_str())
    }

    pub(super) fn project_id(&self, path: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.project_id.as_str())
    }

    pub(super) fn empty(&self) -> bool {
        self.mode == Order::default()
            && self.entries.is_empty()
            && self.grouping.is_default()
            && self.titles.is_empty()
    }
    pub(super) fn forget(&mut self, path: &str) {
        self.entries.retain(|entry| entry.path != path);
        self.titles.remove(path);
        self.grouping.forget_checkout(path);
    }
    pub(super) fn saved_title(&self, path: &str) -> Option<Option<String>> {
        self.entries
            .iter()
            .any(|e| e.path == path)
            .then(|| self.titles.get(path).cloned())
    }

    pub(super) fn title(&self, path: &str) -> Option<&str> {
        self.titles.get(path).map(String::as_str)
    }

    pub(super) fn set_title(&mut self, path: &str, title: Option<&str>) {
        if let Some(title) = title {
            if !self.entries.iter().any(|e| e.path == path) {
                let folder = project_picker_ui::path_display_name(Path::new(path));
                self.register(path, &folder, EpochMs::now().as_millis(), None);
            }
            self.titles.insert(path.to_owned(), title.to_owned());
        } else {
            self.titles.remove(path);
        }
    }

    fn register(&mut self, path: &str, name: &str, created: i64, last_message: Option<i64>) {
        if path.is_empty() || name.is_empty() {
            return;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.path == path) {
            existing.name = name.to_owned();
            if created > 0 && (existing.created <= 0 || created < existing.created) {
                existing.created = created;
            }
            existing.last_message = existing.last_message.max(last_message);
        } else {
            self.entries.push(Entry {
                project_id: bruhs_models::Uuid::new_v4().to_string(),
                path: path.into(),
                name: name.into(),
                created,
                last_message,
            });
        }
    }
}

// Prefer the shortest distinct parent suffix. For siblings with a shared
// custom title, include their actual folder names instead.
fn distinguishing_folder(path: &str, peers: &[&str]) -> PathBuf {
    let folder = Path::new(path);
    let parent = folder.parent().unwrap_or(folder);
    let others = peers.iter().filter(|other| **other != path).map(Path::new);
    let siblings = others.clone().any(|other| other.parent() == Some(parent));
    let context = |p: &Path| {
        if siblings {
            p.to_path_buf()
        } else {
            p.parent().unwrap_or(p).to_path_buf()
        }
    };
    let base = context(folder);
    let mut suffix = PathBuf::new();
    for part in base.components().rev() {
        let prefix = Path::new(part.as_os_str());
        suffix = if suffix.as_os_str().is_empty() {
            prefix.to_owned()
        } else {
            prefix.join(suffix)
        };
        if !others
            .clone()
            .any(|other| context(other).ends_with(&suffix))
        {
            break;
        }
    }
    suffix
}

impl Workspace {
    pub(super) fn restore_project_list(&mut self, cx: &App) {
        use sha2::{Digest, Sha256};
        let saved_entries = self.project_list.entries.len();
        self.migrate_project_list(cx);
        for p in self
            .recent_projects
            .iter()
            .chain(self.active_project.iter())
        {
            if self.project_list.project_id(&p.path).is_none() {
                self.project_list.register(&p.path, &p.name, 0, None);
            }
        }
        // Two reads of a legacy snapshot must agree even before the first save.
        // Fresh registrations use random IDs so re-adding a removed path never
        // silently reconnects personal tasks to a replacement checkout.
        for (index, entry) in self.project_list.entries.iter_mut().enumerate() {
            if index >= saved_entries || entry.project_id.is_empty() {
                entry.project_id = format!("checkout-{:x}", Sha256::digest(entry.path.as_bytes()));
            }
        }
        self.sync_project_records();
        self.follow_active_project();
    }

    fn migrate_project_list(&mut self, cx: &App) {
        // Migrate old workspaces once. Message ordering thereafter is updated by TurnStarted.
        if !self.project_list.entries.is_empty() {
            return;
        }
        for (offset, p) in self.recent_projects.iter().rev().enumerate() {
            // Legacy recents have relative order but no creation timestamp.
            let created = -i64::try_from(self.recent_projects.len() - offset).unwrap_or(i64::MAX);
            self.project_list.register(&p.path, &p.name, created, None);
        }
        for t in &self.threads {
            let chat = t.chat.read(cx);
            if !chat.project_scoped {
                continue;
            }
            let mut sent = chat
                .messages
                .iter()
                .filter(|m| m.role == crate::views::chat::MessageRole::User)
                .filter_map(|m| m.started_at_ms);
            let first = sent.next();
            let last = sent.next_back().or(first);
            self.project_list.register(
                chat.settings_project_path(),
                &t.project_name,
                first.unwrap_or(0),
                last,
            );
        }
    }
    pub(super) fn register_project_message(&mut self, chat: &Entity<ChatView>, cx: &App) {
        let chat = chat.read(cx);
        if chat.project_scoped {
            let is_new = self
                .project_list
                .project_id(chat.settings_project_path())
                .is_none();
            let now = EpochMs::now().as_millis();
            self.project_list.register(
                chat.settings_project_path(),
                &chat.project_name,
                now,
                Some(now),
            );
            if is_new {
                self.sync_project_records();
            }
        }
    }
    pub(super) fn remember_project(
        &mut self,
        project: DesktopProjectLocation,
        cx: &mut Context<'_, Self>,
    ) {
        self.project_list.register(
            &project.path,
            &project.name,
            EpochMs::now().as_millis(),
            None,
        );
        let selected = self
            .active_project
            .as_ref()
            .is_some_and(|active| active.path == project.path);
        project_picker_ui::push_recent_project(&mut self.recent_projects, project);
        self.sync_project_records();
        if selected {
            self.follow_active_project();
        }
        self.refresh_project_identities(cx);
    }
    // Project records are also the existing targets of task and Knowledge links.
    // Never infer a link from a display name, even during migration.
    pub(super) fn sync_project_records(&mut self) {
        let mut labels = BTreeMap::new();
        let mut by_name = BTreeMap::<&str, Vec<&str>>::new();
        for entry in &self.project_list.entries {
            let name = self.project_list.title(&entry.path).unwrap_or(&entry.name);
            by_name.entry(name).or_default().push(&entry.path);
            labels.insert(entry.project_id.as_str(), name.to_owned());
        }
        let personal: BTreeSet<_> = self
            .projects
            .iter()
            .filter(|p| !labels.contains_key(p.id.as_str()))
            .map(|p| p.name.as_str())
            .collect();
        for entry in &self.project_list.entries {
            let name = self.project_list.title(&entry.path).unwrap_or(&entry.name);
            let paths = &by_name[name];
            if paths.len() == 1 && !personal.contains(name) {
                continue;
            }
            let suffix = distinguishing_folder(&entry.path, paths);
            labels.insert(
                entry.project_id.as_str(),
                format!("{name} · {}", suffix.display()),
            );
        }
        let mut seen = BTreeSet::new();
        for project in &mut self.projects {
            if let Some(label) = labels.get(project.id.as_str()) {
                project.name.clone_from(label);
                seen.insert(project.id.as_str());
            }
        }
        let missing: Vec<_> = self
            .project_list
            .entries
            .iter()
            .filter(|entry| !seen.contains(entry.project_id.as_str()))
            .map(|entry| DesktopProject {
                id: entry.project_id.clone(),
                name: labels[entry.project_id.as_str()].clone(),
            })
            .collect();
        self.projects.extend(missing);
        for doc in &mut self.knowledge_documents {
            for link in &mut doc.links {
                if link.kind == KnowledgeLinkKind::Project {
                    if let Some(label) = labels.get(link.target_id.as_str()) {
                        link.label.clone_from(label);
                    }
                }
            }
        }
    }

    pub(super) fn follow_active_project(&mut self) {
        let id = self
            .active_project
            .as_ref()
            .and_then(|p| self.project_list.project_id(&p.path))
            .map(str::to_owned);
        if id == self.selected_project_id {
            return;
        }
        self.selected_project_id = id;
        self.selected_work_item_id = None;
        self.task_detail_menu_open = None;
        self.task_view = tasks_sidebar_ui::TaskView::All;
        self.reset_task_pages();
    }

    pub(super) fn follow_chat_project(&mut self, cx: &App) {
        let project = self.active_thread().and_then(|t| {
            let chat = t.chat.read(cx);
            chat.project_scoped.then(|| DesktopProjectLocation {
                path: chat.settings_project_path().to_owned(),
                name: t.project_name.clone(),
            })
        });
        if let Some(p) = &project {
            if self.project_list.project_id(&p.path).is_none() {
                self.project_list.register(&p.path, &p.name, 0, None);
                self.sync_project_records();
            }
        }
        self.active_project = project;
        self.follow_active_project();
    }

    // A personal project is an explicit selection, even without a checkout.
    pub(super) fn has_project_selection_outside_chat(&self) -> bool {
        self.active_view != AppView::Chat && self.selected_project_id.is_some()
    }

    pub(super) fn tool_project(&self) -> Option<DesktopProjectLocation> {
        if self.has_project_selection_outside_chat() {
            return self.selected_checkout();
        }
        self.active_thread()
            .filter(|thread| !thread.project_path.is_empty())
            .map(|thread| DesktopProjectLocation {
                name: thread.project_name.clone(),
                path: thread.project_path.clone(),
            })
            .or_else(|| self.active_project.clone())
    }

    pub(super) fn selected_checkout(&self) -> Option<DesktopProjectLocation> {
        let id = self.selected_project_id.as_deref()?;
        let entry = self
            .project_list
            .entries
            .iter()
            .find(|e| e.project_id == id)?;
        Some(DesktopProjectLocation {
            path: entry.path.clone(),
            name: entry.name.clone(),
        })
    }

    pub(super) fn detach_project(&mut self, path: &str) {
        if let Some(id) = self.project_list.project_id(path) {
            let used = self
                .work_items
                .iter()
                .any(|item| item.project_id.as_deref() == Some(id))
                || self.knowledge_documents.iter().any(|doc| {
                    doc.links
                        .iter()
                        .any(|link| link.kind == KnowledgeLinkKind::Project && link.target_id == id)
                });
            if !used {
                self.projects.retain(|p| p.id != id);
            }
            if self.selected_project_id.as_deref() == Some(id) {
                self.selected_project_id = None;
                self.reset_task_pages();
            }
        }
        self.project_list.forget(path);
    }

    pub(super) fn listed_projects(&self) -> Vec<DesktopProjectLocation> {
        let mut ordered: Vec<_> = self.project_list.entries.iter().collect();
        match self.project_list.mode {
            Order::LastMessage => {
                ordered.sort_by_key(|p| std::cmp::Reverse((p.last_message, p.created)))
            }
            Order::Created => ordered.sort_by_key(|p| std::cmp::Reverse(p.created)),
            Order::Manual => {}
        }
        let mut list: Vec<_> = ordered
            .into_iter()
            .map(|p| DesktopProjectLocation {
                path: p.path.clone(),
                name: self
                    .project_list
                    .title(&p.path)
                    .unwrap_or(&p.name)
                    .to_owned(),
            })
            .collect();
        for p in &self.recent_projects {
            if !list.iter().any(|e| e.path == p.path) {
                list.push(p.clone());
            }
        }
        list
    }
    pub(super) fn open_palette_project(
        &mut self,
        path: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(id) = self
            .threads
            .iter()
            .filter(|t| {
                t.chat.read(cx).project_scoped && t.chat.read(cx).settings_project_path() == path
            })
            .max_by_key(|t| t.updated_at_ms)
            .map(|t| t.id.clone())
        {
            self.close_transient_surfaces();
            self.select_thread_by_id(&id, cx);
        } else {
            self.open_top_layer(TopLayer::ProjectPicker {
                for_terminal: false,
                thread: None,
                palette_page: None,
            });
            let name = self
                .listed_projects()
                .into_iter()
                .find(|p| p.path == path)
                .map_or(name, |p| p.name);
            self.select_project_location(path, name, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProjectList;
    #[gpui::test]
    fn project_order_preserves_distinct_checkouts_across_modes(cx: &mut gpui::TestAppContext) {
        let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
        workspace.update_in(cx, |this, _, cx| {
            this.recent_projects.clear();
            this.project_list = ProjectList::default();
            this.project_list.register("/a/foo", "foo", 10, Some(40));
            this.project_list.register("/b/foo", "foo", 30, Some(35));
            assert_eq!(this.listed_projects()[0].path, "/a/foo");
            this.project_list.mode = super::Order::Created;
            assert_eq!(this.listed_projects()[0].path, "/b/foo");
            this.project_list.mode = super::Order::Manual;
            this.project_list.register("/b/foo", "foo", 50, Some(90));
            this.project_list = this.snapshot(cx).project_list;
            assert_eq!(this.listed_projects()[0].path, "/a/foo");
            assert_eq!(this.listed_projects().len(), 2);
        });
    }
}
