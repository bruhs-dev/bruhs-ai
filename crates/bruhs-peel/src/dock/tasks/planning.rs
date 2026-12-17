use super::*;
use bruhs_models::{logic::task_detail, RecurrenceRule};

#[derive(Clone)]
pub(crate) enum Command {
    Show,
    Dependencies,
    Back,
    Estimate,
    Repeat,
    Cycle(String),
    Waiting(String),
    Add(u64),
    Remove(u64),
}

pub(super) enum Sheet {
    Fields,
    Dependencies {
        from_fields: bool,
        candidates: Rows,
        links: Rows,
    },
}

fn command(cmd: Command) -> Action {
    edit(Edit::Detail(details::Change::Plan(cmd)))
}

pub(super) fn fields(plan: &WorkItemPlanning) -> View<Action> {
    let estimate = plan.estimate_minutes.map_or_else(
        || "No estimate".into(),
        |minutes| format!("{minutes} minutes"),
    );
    let repeat = plan
        .recurrence
        .map_or("Does not repeat", RecurrenceRule::label);
    let cycle = |key, label: &str, name: &str, cmd| {
        button(key, label, command(cmd)).control_style(ControlStyle {
            text: appearance::small_action(),
            accessibility_label: Some(format!("{name}, {label}")),
            ..Default::default()
        })
    };
    column([
        row([
            cycle(
                "task-estimate",
                &estimate,
                "Cycle task estimate",
                Command::Estimate,
            ),
            cycle(
                "task-repeat",
                repeat,
                "Cycle task recurrence",
                Command::Repeat,
            ),
        ])
        .height(30),
        row([
            input(
                "task-cycle",
                "Cycle",
                plan.cycle.as_deref().unwrap_or_default(),
                |s| command(Command::Cycle(s)),
            ),
            input(
                "task-waiting-on",
                "Waiting on",
                plan.waiting_on.as_deref().unwrap_or_default(),
                |s| command(Command::Waiting(s)),
            ),
        ])
        .gap(6)
        .height(30),
        button(
            "task-dependencies",
            format!("Dependencies ({})", plan.dependency_ids.len()),
            command(Command::Dependencies),
        )
        .height(30),
    ])
    .gap(6)
    .height(102)
}

impl Board {
    fn dependencies(&self, index: usize) -> Sheet {
        let current = &self.items[index];
        let titles: std::collections::HashMap<_, _> = self
            .items
            .iter()
            .map(|t| (t.id.as_str(), t.title.as_str()))
            .collect();
        let candidates = Rows::new(
            self.keys
                .values
                .iter()
                .zip(self.items.iter())
                .filter(|(_, item)| item.id != current.id)
                .map(|(&key, item)| Item::new(key, item.title.as_str())),
        )
        .expect("unique task keys");
        let links = Rows::new(
            (0u64..)
                .zip(&current.planning.dependency_ids)
                .map(|(key, id)| {
                    Item::new(
                        key,
                        titles
                            .get(id.as_str())
                            .copied()
                            .unwrap_or(task_detail::MISSING_DEPENDENCY_LABEL),
                    )
                }),
        )
        .expect("dependency positions");
        Sheet::Dependencies {
            from_fields: matches!(self.planning, Some(Sheet::Fields)),
            candidates,
            links,
        }
    }
    pub(super) fn planning_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let sheet = self.planning.as_ref()?;
        let task = self.items.get(self.keys.index(self.selected?)?)?;
        let dismiss = command(Command::Back);
        let width = (bounds.width - 24.).clamp(0., 420.);
        let mut body = Vec::new();
        let height = match sheet {
            Sheet::Fields => {
                body.push(heading("task-planning-heading", "Planning"));
                body.push(fields(&task.planning));
                220.
            }
            Sheet::Dependencies {
                candidates, links, ..
            } => {
                body.push(heading("task-planning-heading", "Dependencies"));
                body.push(label("task-add-heading", task_detail::ADD_DEPENDENCY_LABEL));
                if candidates.items().is_empty() {
                    body.push(label("task-no-others", "No other tasks"));
                } else {
                    body.push(list_box(
                        "task-add-dependency",
                        task_detail::ADD_DEPENDENCY_PICKER_LABEL,
                        candidates.clone(),
                        |key| command(Command::Add(key)),
                    ));
                }
                if !links.items().is_empty() {
                    body.push(label(
                        "task-remove-heading",
                        task_detail::REMOVE_DEPENDENCY_LABEL,
                    ));
                    body.push(list_box(
                        "task-remove-dependency",
                        task_detail::REMOVE_DEPENDENCY_LABEL,
                        links.clone(),
                        |key| command(Command::Remove(key)),
                    ));
                }
                460.
            }
        };
        let height = (bounds.height - 24.).clamp(0., height);
        body.push(button("task-planning-close", "Close", dismiss.clone()));
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .gap(8)
                .padding(14)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss,
        })
    }

    pub(super) fn plan(&mut self, index: usize, cmd: Command, cx: &mut Context<Action>) -> bool {
        let mut link = None;
        match &cmd {
            Command::Show => {
                self.planning = Some(Sheet::Fields);
                cx.focus("task-estimate");
                return false;
            }
            Command::Dependencies => {
                let sheet = self.dependencies(index);
                cx.focus(if self.items.len() > 1 {
                    "task-add-dependency"
                } else if !self.items[index].planning.dependency_ids.is_empty() {
                    "task-remove-dependency"
                } else {
                    "task-planning-close"
                });
                self.planning = Some(sheet);
                return false;
            }
            Command::Back | Command::Add(_) | Command::Remove(_) => {
                let Some(sheet) = self.planning.take() else {
                    return false;
                };
                let Sheet::Dependencies { from_fields, .. } = sheet else {
                    cx.focus(if self.inline_planning {
                        "task-estimate"
                    } else {
                        "task-planning"
                    });
                    return false;
                };
                self.planning = from_fields.then_some(Sheet::Fields);
                cx.focus(if self.inline_planning || from_fields {
                    "task-dependencies"
                } else {
                    "task-planning"
                });
                match cmd {
                    Command::Add(key) => {
                        let Some(other) = self.keys.index(key).filter(|&i| i != index) else {
                            return false;
                        };
                        link = Some(self.items[other].id.clone());
                    }
                    Command::Remove(key) => {
                        let Some(id) = usize::try_from(key)
                            .ok()
                            .and_then(|i| self.items[index].planning.dependency_ids.get(i))
                        else {
                            return false;
                        };
                        link = Some(id.clone());
                    }
                    _ => return false,
                }
            }
            _ => {}
        }
        let task = Arc::make_mut(&mut Arc::make_mut(&mut self.items)[index]);
        let p = &mut task.planning;
        match cmd {
            Command::Add(_) => p.add_dependency(&link.expect("validated dependency")),
            Command::Remove(_) => p.remove_dependency(&link.expect("validated dependency")),
            Command::Estimate => {
                p.estimate_minutes = match p.estimate_minutes {
                    None => Some(15),
                    Some(15) => Some(30),
                    Some(30) => Some(45),
                    Some(45) => Some(60),
                    Some(60) => Some(90),
                    Some(90) => Some(120),
                    Some(120) => Some(240),
                    _ => None,
                };
                true
            }
            Command::Repeat => {
                p.recurrence = match p.recurrence {
                    None => Some(RecurrenceRule::Daily),
                    Some(RecurrenceRule::Daily) => Some(RecurrenceRule::Weekdays),
                    Some(RecurrenceRule::Weekdays) => Some(RecurrenceRule::Weekly),
                    Some(RecurrenceRule::Weekly) => Some(RecurrenceRule::Monthly),
                    Some(RecurrenceRule::Monthly) => None,
                };
                true
            }
            Command::Cycle(s) => {
                details::replace(&mut p.cycle, (!s.trim().is_empty()).then_some(s))
            }
            Command::Waiting(s) => {
                details::replace(&mut p.waiting_on, (!s.trim().is_empty()).then_some(s))
            }
            _ => false,
        }
    }
}
