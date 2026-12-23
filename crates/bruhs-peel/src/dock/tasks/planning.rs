use super::*;
use bruhs_models::{logic::task_detail, num::ToIntSaturating, RecurrenceRule};

#[derive(Clone)]
pub(crate) enum Command {
    Show,
    Dependencies,
    Back,
    Estimate(u64),
    Repeat(u64),
    Cycle(String),
    Waiting(String),
    Add(u64),
    Remove(u64),
    Detach(u64, String),
}

pub(super) enum Sheet {
    Fields,
    Dependencies(Box<Dependencies>),
}

pub(super) struct Dependencies {
    from_fields: bool,
    owner: u64,
    anchor: Option<Rect>,
    targets: Vec<String>,
    candidates: Rows,
    links: Rows,
}

const GROUP: Key = "task-dependency-actions";

fn command(cmd: Command) -> Action {
    edit(Edit::Detail(details::Change::Plan(cmd)))
}

pub(super) fn dependency_navigation(view: View<Action>) -> View<Action> {
    if cfg!(target_os = "macos") {
        view.focus_group(GROUP)
    } else {
        view
    }
}

pub(super) fn fields(owner: u64, plan: &WorkItemPlanning) -> View<Action> {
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
            tab_moves_focus: true,
            ..Default::default()
        })
    };
    column([
        row([
            cycle(
                "task-estimate",
                &estimate,
                "Cycle task estimate",
                Command::Estimate(owner),
            ),
            cycle(
                "task-repeat",
                repeat,
                "Cycle task recurrence",
                Command::Repeat(owner),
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
        dependency_navigation(button(
            "task-dependencies",
            format!("Dependencies ({})", plan.dependency_ids.len()),
            command(Command::Dependencies),
        ))
        .height(30),
    ])
    .gap(6)
    .height(102)
}

impl Board {
    fn dependencies(&mut self, index: usize, anchor: Option<Rect>) -> Sheet {
        let current = &self.items[index];
        let titles: std::collections::HashMap<_, _> = self
            .items
            .iter()
            .map(|t| (t.id.as_str(), t.title.as_str()))
            .collect();
        let placeholder = (cfg!(target_os = "macos") && self.items.len() > 1)
            .then(|| Item::new(u64::MAX, task_detail::ADD_DEPENDENCY_LABEL));
        let candidates = Rows::new(
            placeholder.into_iter().chain(
                self.keys
                    .values
                    .iter()
                    .zip(self.items.iter())
                    .filter(|(_, item)| item.id != current.id)
                    .map(|(&key, item)| Item::new(key, item.title.as_str())),
            ),
        )
        .expect("unique task keys");
        let links = Rows::new(
            (self.next_dependency..)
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
        self.next_dependency += u64::try_from(links.items().len()).expect("dependency count");
        Sheet::Dependencies(Box::new(Dependencies {
            owner: self.keys.values[index],
            anchor,
            targets: current.planning.dependency_ids.clone(),
            from_fields: matches!(self.planning, Some(Sheet::Fields)),
            candidates,
            links,
        }))
    }
    pub(super) fn planning_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let sheet = self.planning.as_ref()?;
        let task = self.items.get(self.keys.index(self.selected?)?)?;
        let dismiss = command(Command::Back);
        let width = (bounds.width - 24.).clamp(0., 420.);
        let mut body = Vec::new();
        let mut origin = None;
        let height = match sheet {
            Sheet::Fields => {
                body.push(heading("task-planning-heading", "Planning"));
                body.push(fields(self.selected?, &task.planning));
                if let Some((links, height)) =
                    self.planning_links(self.selected?, task, (width - 28.).to_u16_saturating(), 6)
                {
                    body.push(links);
                    body = vec![column(body)
                        .gap(8)
                        .scroll_y_fit("task-plan-scroll")
                        .scroll_label("Planning")];
                    220. + 8. + f64::from(height)
                } else {
                    220.
                }
            }
            Sheet::Dependencies(menu) => {
                let Dependencies {
                    candidates,
                    links,
                    anchor,
                    from_fields,
                    ..
                } = menu.as_ref();
                if cfg!(target_os = "macos") && !from_fields && self.inline_planning {
                    origin = *anchor;
                }
                if origin.is_none() {
                    body.push(heading("task-planning-heading", "Dependencies"));
                }
                if !cfg!(target_os = "macos") {
                    body.push(label("task-add-heading", task_detail::ADD_DEPENDENCY_LABEL));
                }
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
                if cfg!(target_os = "macos") {
                    let rows = candidates
                        .items()
                        .len()
                        .max(links.items().len())
                        .clamp(1, 6);
                    let height = f64::from(u16::try_from(rows).expect("bounded rows")) * 30. + 8.;
                    let title = if origin.is_none() { 36. } else { 0. };
                    title
                        + 72.
                        + height
                        + if links.items().is_empty() {
                            0.
                        } else {
                            36. + height
                        }
                } else {
                    460.
                }
            }
        };
        let height = (bounds.height - 24.).clamp(0., height);
        body.push(button("task-planning-close", "Close", dismiss.clone()));
        Some(Dialog {
            bounds: origin.map_or(
                Rect {
                    x: (bounds.width - width) / 2.,
                    y: (bounds.height - height) / 2.,
                    width,
                    height,
                },
                |anchor| anchor.popover_below(bounds, (anchor.width.max(280.), height), 4., 8.),
            ),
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
            Command::Cycle(_) | Command::Waiting(_) => {}
            Command::Show => {
                self.planning = Some(Sheet::Fields);
                cx.focus("task-estimate");
                return false;
            }
            Command::Dependencies => {
                let sheet = self.dependencies(index, cx.button_anchor());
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
            Command::Repeat(owner) | Command::Estimate(owner) | Command::Detach(owner, _) => {
                if self.selected != Some(*owner)
                    || self.keys.values[index] != *owner
                    || !(matches!(self.planning, Some(Sheet::Fields))
                        || (self.inline_planning && !self.editing()))
                {
                    return false;
                }
                if let Command::Detach(_, id) = &cmd {
                    if !self.items[index].planning.dependency_ids.contains(id) {
                        return false;
                    }
                    cx.focus("task-dependencies");
                    link = Some(id.clone());
                }
            }
            Command::Back | Command::Add(_) | Command::Remove(_) => {
                if !matches!(cmd, Command::Back) {
                    let Some(Sheet::Dependencies(menu)) = self.planning.as_ref() else {
                        return false;
                    };
                    if menu.owner != self.keys.values[index]
                        || match cmd {
                            Command::Remove(k) => menu.links.position(k).is_none(),
                            Command::Add(k) => menu.candidates.position(k).is_none(),
                            _ => false,
                        }
                    {
                        return false;
                    }
                }
                let Some(sheet) = self.planning.take() else {
                    return false;
                };
                let Sheet::Dependencies(menu) = sheet else {
                    cx.focus(if self.inline_planning {
                        "task-estimate"
                    } else {
                        "task-planning"
                    });
                    return false;
                };
                let Dependencies {
                    from_fields,
                    targets,
                    links,
                    ..
                } = *menu;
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
                        let Some(id) = links.position(key).and_then(|i| targets.get(i)) else {
                            return false;
                        };
                        link = Some(id.clone());
                    }
                    _ => return false,
                }
            }
        }
        let task = Arc::make_mut(&mut Arc::make_mut(&mut self.items)[index]);
        let p = &mut task.planning;
        match cmd {
            Command::Add(_) => p.add_dependency(&link.expect("validated dependency")),
            Command::Remove(_) | Command::Detach(..) => {
                p.remove_dependency(&link.expect("validated dependency"))
            }
            Command::Estimate(_) => {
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
            Command::Repeat(_) => {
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

const DEPENDENCIES: [Key; 8] = [
    "task-dependency-0",
    "task-dependency-1",
    "task-dependency-2",
    "task-dependency-3",
    "task-dependency-4",
    "task-dependency-5",
    "task-dependency-6",
    "task-dependency-7",
];

impl Board {
    pub(super) fn planning_links(
        &self,
        key: u64,
        task: &Task,
        width: u16,
        summary_gap: u16,
    ) -> Option<(View<Action>, u16)> {
        let plan = &task.planning;
        if !cfg!(target_os = "macos")
            || (plan.dependency_ids.is_empty() && plan.time_block_event_ids.is_empty())
        {
            return None;
        }
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let text = peel::TextStyle {
            font: appearance::medium(),
            size: 12,
            foreground: Some(peel::Rgb::from_hex(palette.text[1])),
            ..theme.body
        };
        let mut body = Vec::new();
        if !plan.dependency_ids.is_empty() {
            let chips = DEPENDENCIES
                .iter()
                .zip(&plan.dependency_ids)
                .map(|(button_key, id)| {
                    let title = task_detail::dependency_title(
                        id,
                        self.items
                            .iter()
                            .map(|item| (item.id.as_str(), item.title.as_str())),
                    );
                    let characters = u16::try_from(title.len()).unwrap_or(u16::MAX);
                    let chip_width = characters.saturating_mul(8).saturating_add(34).min(width);
                    (
                        chip_width,
                        button(button_key, title, command(Command::Detach(key, id.clone())))
                            .focus_group(GROUP)
                            .width(chip_width)
                            .control_style(ControlStyle {
                                text,
                                leading: true,
                                text_padding: Some((10, 0)),
                                trailing_caption: Some(("×".into(), text)),
                                truncate_tail: true,
                                accessibility_label: Some(format!(
                                    "{}: {title}",
                                    task_detail::REMOVE_DEPENDENCY_LABEL
                                )),
                                ..Default::default()
                            })
                            .background(peel::Rgb::from_hex(palette.surface[2]))
                            .corner_radius(8)
                            .height(28),
                    )
                });
            body.extend(panel::chip_rows(width, chips));
        }
        if plan.dependency_ids.len() > DEPENDENCIES.len() {
            body.push(
                button(
                    "task-all-dependencies",
                    format!("All dependencies ({})", plan.dependency_ids.len()),
                    command(Command::Dependencies),
                )
                .focus_group(GROUP)
                .height(28),
            );
        }
        let rows = u16::try_from(body.len()).expect("bounded dependency rows");
        let mut height = rows * 28 + rows.saturating_sub(1) * 6;
        let mut groups = Vec::new();
        if rows > 0 {
            groups.push(column(body).gap(6).height(height));
        }
        let count = plan.time_block_event_ids.len();
        if count > 0 {
            height += 34;
            if rows > 0 {
                height += summary_gap;
            }
            let accent = peel::Rgb::from_hex(palette.accent[3]);
            groups.push(
                column([label(
                    "task-focus-blocks",
                    format!("Scheduled in {count} focus block(s)"),
                )
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::prose().code,
                        size: 13,
                        foreground: Some(peel::Rgb::from_hex(palette.accent[1])),
                        ..text
                    },
                    ..Default::default()
                })
                .height(18)])
                .padding_xy(12, 8)
                .background(appearance::overlay(theme.surface, accent, 10))
                .corner_radius(8)
                .height(34),
            );
        }
        Some((column(groups).gap(summary_gap).height(height), height))
    }
}
