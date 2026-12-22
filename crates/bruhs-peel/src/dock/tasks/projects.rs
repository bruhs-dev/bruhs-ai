use super::*;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Project {
    pub(crate) id: String,
    pub(in crate::dock) name: String,
}

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Scope,
    New,
    Detail(u64),
}

impl Picker {
    pub(super) fn origin(self) -> Key {
        match self {
            Self::Scope => "task-project-menu",
            Self::New => "new-task-project",
            Self::Detail(_) => "task-change-project",
        }
    }
}

#[derive(Default)]
pub(super) struct Projects {
    pub records: Arc<Vec<Project>>,
    pub keys: Keys,
    pub checkouts: Arc<CheckoutList>,
    pub linked_ids: std::collections::HashSet<String>,
    pub selected: Option<String>,
    pub picker: Option<Picker>,
    rows: Rows,
}

impl Projects {
    pub(super) fn linked(&self, id: &str) -> bool {
        self.linked_ids.contains(id)
    }
    pub(super) fn name(&self, id: Option<&str>) -> Option<&str> {
        let id = id?;
        self.records
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
    }

    pub(super) fn refresh(&mut self, items: &[Arc<Task>]) {
        self.keys.extend(self.records.len());
        if self.records.is_empty() {
            self.rows = Rows::default();
            return;
        }
        let mut counts = std::collections::HashMap::new();
        for task in items.iter().filter(|t| !t.status().is_completed()) {
            if let Some(id) = task.project_id.as_deref() {
                *counts.entry(id).or_insert(0usize) += 1;
            }
        }
        let commands: Arc<[peel::RowCommand]> = Arc::from([peel::RowCommand {
            key: "delete-project",
            label: "Delete project".into(),
        }]);
        self.rows = Rows::new(
            self.keys
                .values
                .iter()
                .copied()
                .zip(self.records.iter())
                .map(|(key, p)| {
                    let mut row = Item::new(key, p.name.as_str());
                    if !self.linked(&p.id) {
                        row = row.context_menu(commands.clone());
                    }
                    if let Some(count) = counts.get(p.id.as_str()) {
                        row.trailing(count.to_string())
                    } else {
                        row
                    }
                }),
        )
        .expect("project indices");
    }

    pub(super) fn list(&self) -> View<Action> {
        let list = list_box("task-projects", "Projects", self.rows.clone(), |id| {
            edit(Edit::Scope(id))
        })
        .on_context_menu(|id, _| edit(Edit::Remove(Remove::Project(id))));
        match self
            .keys
            .values
            .iter()
            .copied()
            .zip(self.records.iter())
            .find(|(_, p)| Some(&p.id) == self.selected.as_ref())
        {
            Some((id, _)) => list.active_row(id),
            None => list,
        }
    }
    pub(super) fn id(&self, key: u64) -> Option<&str> {
        self.records
            .get(self.keys.index(key)?)
            .map(|p| p.id.as_str())
    }

    pub(super) fn button(&self, picker: Picker, id: Option<&str>) -> View<Action> {
        let name = self.name(id).unwrap_or("No project");
        button(picker.origin(), name, edit(Edit::PickProject(picker)))
            .height(30)
            .control_style(ControlStyle {
                accessibility_label: Some(format!("Project, {name}")),
                accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                ..Default::default()
            })
    }
}

impl Board {
    pub(in crate::dock) fn knowledge_project(&self) -> Option<&Project> {
        let id = self.projects.selected.as_ref()?;
        self.projects.records.iter().find(|p| &p.id == id)
    }
    pub(in crate::dock) fn knowledge_checkout(&self) -> Option<&str> {
        let project = self.knowledge_project()?;
        let mut folders = self
            .projects
            .checkouts
            .entries
            .iter()
            .filter(|e| e.project_id == project.id)
            .map(|e| e.path.as_str());
        let first = folders.next().unwrap_or_default();
        Some(if folders.all(|folder| folder == first) {
            first
        } else {
            ""
        })
    }

    pub(super) fn title(&self) -> &str {
        match self.projects.selected.as_deref() {
            Some(id) => self.projects.name(Some(id)).unwrap_or("Project"),
            None => self.view.name(),
        }
    }
    pub(crate) fn close_picker(&mut self, cx: &mut Context<Action>) {
        if let Some(picker) = self.projects.picker.take() {
            cx.focus(picker.origin());
        }
    }

    pub(super) fn picker_dialog(&self, picker: Picker, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 24.).clamp(0., 360.);
        let height = (bounds.height - 24.).clamp(0., 460.);
        let dismiss = edit(Edit::ClosePicker);
        let list = if matches!(picker, Picker::Scope) {
            self.sidebar()
        } else {
            let id = match picker {
                Picker::New => self.form.as_ref().and_then(|f| f.project_id.as_ref()),
                Picker::Detail(key) => self.items[self.keys.index(key).expect("selected task")]
                    .project_id
                    .as_ref(),
                Picker::Scope => unreachable!(),
            };
            let mut selected = 0;
            let rows = Rows::new(
                std::iter::once(Item::new(0, "No project")).chain(
                    self.projects
                        .keys
                        .values
                        .iter()
                        .map(|id| id + 1)
                        .zip(self.projects.records.iter())
                        .map(|(key, p)| {
                            if Some(&p.id) == id {
                                selected = key;
                            }
                            Item::new(key, p.name.as_str())
                        }),
                ),
            )
            .expect("project option indices");
            list_box("task-project-options", "Project", rows, |key| {
                edit(Edit::Assign(key))
            })
            .active_row(selected)
            .initial_selection(selected)
        };
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([
                heading("project-picker-heading", "Projects").height(28),
                list,
                button("task-project-cancel", "Cancel", dismiss.clone()).height(32),
            ])
            .gap(6)
            .padding(12)
            .background(appearance::theme().surface)
            .corner_radius(12),
            dismiss,
        }
    }
}
