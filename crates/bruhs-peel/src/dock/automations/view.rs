use super::*;
use peel::{document, input};

const DAYS: [(Key, &str, &str); 7] = [
    ("automation-mon", "Mo", "Monday"),
    ("automation-tue", "Tu", "Tuesday"),
    ("automation-wed", "We", "Wednesday"),
    ("automation-thu", "Th", "Thursday"),
    ("automation-fri", "Fr", "Friday"),
    ("automation-sat", "Sa", "Saturday"),
    ("automation-sun", "Su", "Sunday"),
];

pub(super) fn rows(items: Vec<Item>) -> Rows {
    Rows::new(items)
        .expect("unique automation rows")
        .with_cells(60, |item, theme| {
            let text = |key, value: &str, style| {
                label(key, value).control_style(ControlStyle {
                    text: style,
                    ..Default::default()
                })
            };
            column([
                row([
                    text("workflow-name", &item.label, theme.body),
                    text(
                        "workflow-state",
                        item.trailing.as_deref().unwrap_or_default(),
                        theme.secondary,
                    )
                    .width(90),
                ])
                .gap(8)
                .height(20),
                text(
                    "workflow-trigger",
                    item.detail.as_deref().unwrap_or_default(),
                    theme.secondary,
                )
                .height(20),
            ])
            .padding_xy(12, 8)
            .gap(4)
        })
}

pub(super) fn note(key: Key, value: impl Into<String>) -> View<Action> {
    label(key, value.into()).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}

impl Tab {
    pub(super) fn info(self) -> (Key, &'static str, &'static str) {
        match self {
            Self::Local => ("automation-tab-local", "Workflows", icons::LIST_CHECKS),
            Self::Scheduled => ("automation-tab-scheduled", "Scheduled tasks", icons::CLOCK),
            Self::Agents => ("automation-tab-agents", "Other triggers", icons::ACTIVITY),
            Self::Grants => ("automation-tab-grants", "Permissions", icons::USERS),
        }
    }
    fn empty(self) -> &'static str {
        match self {
            Self::Local => "No saved workflows in this workspace.",
            Self::Scheduled => "No scheduled tasks yet.",
            Self::Agents => "No other triggers configured.",
            Self::Grants => "No permissions available.",
        }
    }
}

impl Sidebar {
    fn automation_tabs(&self, sidebar: bool) -> Vec<View<Action>> {
        let page = &self.dock.automations;
        let theme = appearance::theme();
        [Tab::Local, Tab::Scheduled, Tab::Agents, Tab::Grants]
            .into_iter()
            .filter(|tab| match tab {
                Tab::Local | Tab::Grants => self.dock.library.available(),
                _ => page.host.is_some(),
            })
            .map(|tab| {
                let (key, title, icon) = tab.info();
                let control = button(key, title, edit(Edit::Tab(tab)))
                    .height(32)
                    .enabled(!page.loading)
                    .control_style(ControlStyle {
                        text: if sidebar {
                            theme.body
                        } else {
                            appearance::small_action()
                        },
                        leading: sidebar,
                        centered: !sidebar,
                        svg: sidebar.then(|| appearance::icon(icon, "").bytes),
                        svg_spacing: 8,
                        text_padding: sidebar.then_some((8, 0)),
                        ..Default::default()
                    });
                if tab == page.tab {
                    control.background(theme.selection).corner_radius(7)
                } else {
                    control
                }
            })
            .collect()
    }
    pub(crate) fn automation_sidebar(&self) -> View<Action> {
        let controls = column(self.automation_tabs(true).into_iter().chain([spacer()]))
            .gap(4)
            .padding(8);
        if let Some(tabs) = self.agents_tabs() {
            column([tabs, controls]).gap(4)
        } else {
            controls
        }
    }

    pub(in crate::dock) fn automation_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let page = &self.dock.automations;
        if let Some(main) = page.conversations.view() {
            return row((self.visible && !compact)
                .then(|| self.sidebar(false))
                .into_iter()
                .chain([main]))
            .gap(0);
        }
        let narrow = compact || (cfg!(target_os = "macos") && self.visible && bounds.width < 840.);
        let mut children = vec![row([
            self.dock_back(compact),
            heading("automation-heading", page.tab.info().1),
            button("automation-reload", "Refresh", edit(Edit::Reload))
                .width(74)
                .enabled(!page.loading),
            button("automation-chat", "Chat", action(Event::Chat)).width(48),
        ])
        .height(if compact { 44 } else { 32 })
        .center_items()];
        if compact || !self.visible {
            children.extend(self.agents_tabs());
            let mut tabs = self.automation_tabs(false);
            while !tabs.is_empty() {
                children.push(row(tabs.drain(..2.min(tabs.len()))).height(32).gap(6));
            }
        }
        #[cfg(target_os = "macos")]
        if page.host.is_some() && page.active.is_none() {
            children.push(crate::dock::settings::notifications::agents::shortcut());
        }
        if cfg!(target_os = "macos") && page.offers_linked_tasks() && self.has_linked_projects() {
            children.push(
                button(
                    "automation-linked",
                    "Shared task conversations",
                    crate::projects::links::scheduled(),
                )
                .height(32),
            );
        }
        let pad = if narrow { 10 } else { 18 };
        let side = if self.visible && !compact {
            f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            0.
        };
        self.automation_content(
            &mut children,
            narrow,
            bounds.width - side - f64::from(2 * pad),
        );
        let main = column(children).gap(10).padding(pad);
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([main]))
        .gap(0)
    }
    pub(in crate::dock) fn automation_content(
        &self,
        children: &mut Vec<View<Action>>,
        compact: bool,
        width: f64,
    ) {
        let page = &self.dock.automations;
        let writable = page.tab == Tab::Scheduled
            && (page.routine.is_none() || self.dock.crew.routines_writable())
            && page.data.remote.is_some()
            && self.can_change_automations();
        if page.loading || page.fetching {
            children.push(
                note(
                    "automation-loading",
                    if page.loading {
                        "Loading workflows…"
                    } else {
                        "Loading run history…"
                    },
                )
                .height(26),
            );
        }
        if let Some(error) = page.error.as_ref().or(page.data.error.as_ref()) {
            children.push(note("automation-error", error).height(44));
        }
        if page.loading {
            children.push(spacer());
        } else if let Some(detail) = &page.detail {
            if page.active.is_some() {
                let mut controls = vec![
                    button("automation-back", "Back", edit(Edit::Back)),
                    button(
                        "automation-history",
                        if page.history { "Details" } else { "History" },
                        edit(Edit::History),
                    ),
                ];
                controls.extend(page.open_thread_button());
                let navigation = controls.len();
                if let Some(task) = page.task().filter(|_| writable && !page.history) {
                    if task.source.kind.is_scheduled_task()
                        && !matches!(task.source.kind, SourceKind::Webhook)
                    {
                        controls.push(button("automation-edit", "Edit", edit(Edit::Modify)));
                        if page.routine.is_none() && service::can_run(&task) {
                            controls.push(button("automation-run", "Run now", edit(Edit::Run)));
                        }
                    }
                    controls.push(button(
                        "automation-toggle",
                        if task.enabled() { "Pause" } else { "Resume" },
                        edit(Edit::Toggle),
                    ));
                    if page.routine.is_none() && service::can_delete(&task) {
                        controls.push(button("automation-delete", "Delete", edit(Edit::Delete)));
                    }
                }
                if compact && controls.len() > 4 {
                    let actions = controls.split_off(navigation);
                    children.push(row(controls).height(34).gap(6));
                    children.push(row(actions).height(34).gap(6));
                } else {
                    children.push(row(controls).height(34).gap(6));
                }
            }
            children.push(document(
                "automation-detail",
                if page.history { "History" } else { "Details" },
                detail.clone(),
            ));
        } else {
            if writable {
                let project = page
                    .routine
                    .as_ref()
                    .map(|a| a.name.as_str())
                    .or_else(|| project_folder(&self.threads[&self.current]));
                children.push(
                    row([
                        note(
                            "automation-project",
                            project.unwrap_or("Choose a project in Chat to create a task."),
                        ),
                        button(
                            "automation-new",
                            if page.routine.is_some() {
                                "New automation"
                            } else {
                                "New task"
                            },
                            edit(Edit::New),
                        )
                        .width(if page.routine.is_some() { 148 } else { 104 })
                        .enabled(project.is_some())
                        .background(appearance::theme().selection)
                        .corner_radius(7),
                    ])
                    .center_items()
                    .gap(10)
                    .height(if compact { 48 } else { 34 }),
                );
            }
            if page.rows.items().is_empty() {
                if page.data.error.is_none() {
                    children.push(
                        note(
                            "automation-empty",
                            if page.routine.is_some() {
                                "No routines yet."
                            } else {
                                page.tab.empty()
                            },
                        )
                        .height(38),
                    );
                }
                children.push(spacer());
            } else {
                children.push(page.list(writable, width));
                if page.scheduled_cards.is_some() {
                    let help = match (writable, compact) {
                        (true, false) => {
                            "Return for details   ·   ⇧ Return for history   ·   Space to pause or resume"
                        }
                        (true, true) => "⇧ Return for history · Space to toggle",
                        _ => "Return for details   ·   ⇧ Return for history",
                    };
                    children.push(note("automation-list-help", help).height(20));
                }
            }
        }
    }
}

impl Editor {
    fn fields(&self) -> Vec<View<Action>> {
        let theme = appearance::theme();
        let mut children = vec![
            heading(
                "automation-dialog-title",
                if self.new {
                    "New scheduled task"
                } else {
                    "Edit scheduled task"
                },
            )
            .height(26),
            note(
                "automation-folder",
                std::path::Path::new(&self.original.agent.project_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&self.original.agent.project_path),
            )
            .height(22),
            input("automation-title", "Task title", &self.title, |text| {
                edit(Edit::Field(Field::Title, text))
            })
            .height(34),
            note(
                "automation-prompt-label",
                if self.locked || self.selected_thread().is_some() {
                    "Task instructions · shared agent stays unchanged"
                } else {
                    "Agent instructions"
                },
            )
            .height(24),
            peel::editor(
                "automation-prompt",
                "Task prompt",
                self.id,
                &self.prompt,
                |text| edit(Edit::Field(Field::Prompt, text)),
            )
            .control_style(ControlStyle {
                text_padding: Some((10, 8)),
                fill: Some(theme.surface),
                ..appearance::outline(&theme, theme.surface)
            }),
        ];
        let options = [
            (Timing::Keep, "automation-keep", "Keep"),
            (Timing::Daily, "automation-daily", "At a time"),
            (Timing::Once, "automation-once", "Once"),
            (Timing::Every, "automation-every", "Every interval"),
        ];
        children.push(
            row(options
                .into_iter()
                .filter(|(choice, ..)| *choice != Timing::Keep || !self.new)
                .map(|(choice, key, title)| {
                    let selected = self.timing == choice;
                    let control = button(key, title, edit(Edit::Timing(choice)))
                        .radio_group("automation-timing", selected);
                    if selected {
                        control.background(theme.selection).corner_radius(7)
                    } else {
                        control
                    }
                }))
            .gap(5)
            .height(32),
        );
        if self.timing == Timing::Keep {
            children.push(
                note(
                    "automation-existing",
                    record::schedule(&self.original.source.kind),
                )
                .height(34),
            );
        } else {
            let caption = match self.timing {
                Timing::Every if self.seconds => "Every (seconds)",
                Timing::Every => "Every (minutes)",
                Timing::Daily => "Times (HH:MM)",
                _ => "Local (YYYY-MM-DD HH:MM)",
            };
            let mut timing = vec![
                note("automation-time-label", caption),
                input("automation-time", caption, self.schedule(), |text| {
                    edit(Edit::Field(Field::Schedule, text))
                }),
            ];
            if self.timing == Timing::Daily {
                children.push(
                    row(DAYS
                        .into_iter()
                        .enumerate()
                        .map(|(index, (key, title, label))| {
                            let day = u8::try_from(index + 1).expect("weekday");
                            let selected = self.weekdays.is_empty() || self.weekdays.contains(&day);
                            let cell = button(key, title, edit(Edit::Day(day)))
                                .control_style(ControlStyle {
                                    accessibility_label: Some(label.into()),
                                    ..Default::default()
                                })
                                .toggled(selected)
                                .focus_group("automation-days");
                            if selected {
                                cell.background(theme.selection).corner_radius(7)
                            } else {
                                cell
                            }
                        }))
                    .height(32)
                    .gap(4)
                    .accessibility_group("automation-weekdays", "Days"),
                );
                timing.push(input("automation-zone", "Time zone", &self.zone, |text| {
                    edit(Edit::Field(Field::Zone, text))
                }));
            }
            children.push(row(timing).gap(6).height(34).center_items());
        }
        children.push(
            button(
                if self.checking {
                    "automation-model-load"
                } else {
                    "automation-model"
                },
                if self.checking {
                    "Loading models…".into()
                } else {
                    format!("Model · {}", self.selected_model())
                },
                edit(Edit::NextModel),
            )
            .enabled(
                !self.locked
                    && self.selected_thread().is_none()
                    && !self.models.is_empty()
                    && (self.models.len() > 1 || !self.models.contains(&self.model)),
            )
            .height(32),
        );
        self.destination_fields(&mut children);
        if self.selected_thread().is_none()
            && (!self.destination.is_agent() || !self.can_change_destination)
        {
            self.workspace_fields(&mut children);
        }
        children
    }
}

impl Automations {
    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if let Some(linked) = &self.linked {
            if let Some(workspace) = linked.scheduled_workspace(bounds) {
                return Some(workspace);
            }
            let width = (bounds.width - 24.).clamp(0., 1050.);
            let height = (bounds.height - 24.).max(0.);
            return Some(Dialog {
                bounds: Rect {
                    x: (bounds.width - width) / 2.,
                    y: (bounds.height - height) / 2.,
                    width,
                    height,
                },
                body: linked
                    .view(Default::default())
                    .padding(16)
                    .background(appearance::theme().window)
                    .corner_radius(12),
                dismiss: crate::projects::links::back(),
            });
        }
        let form = self.editor.as_ref()?;
        if let Some(picker) = &form.thread_picker {
            return Some(picker.dialog(bounds, form.selected_thread().is_some()));
        }
        if form.choosing_destination {
            return Some(form.destination_dialog(bounds));
        }
        if let Some(picker) = &form.branches {
            return Some(picker.dialog(bounds));
        }
        let snapshot = self.data.remote.as_ref()?;
        let theme = appearance::theme();
        let width = (bounds.width - 24.).clamp(0., if form.discard { 560. } else { 680. });
        let height = (bounds.height - 24.).clamp(
            0.,
            if form.discard {
                185.
            } else if matches!(form.plan, Some(Intent::Delete)) {
                340.
            } else if form.plan.is_some() {
                560.
            } else {
                720.
            },
        );
        let mut children = Vec::new();
        let (cancel, submit, key, event, enabled) = if form.discard {
            children.push(heading("automation-dialog-title", "Discard changes?").height(32));
            children.push(note(
                "automation-discard-message",
                "Your changes to this task haven’t been saved.",
            ));
            (
                "Keep editing",
                "Discard",
                "automation-discard",
                Edit::Discard,
                true,
            )
        } else if let Some(intent) = &form.plan {
            let (task, title, confirm, back) = match intent {
                Intent::Save(task, _) => (
                    task.as_ref(),
                    if task.enabled() {
                        "Review changes to active task"
                    } else {
                        "Review paused task"
                    },
                    "Save task",
                    "Back",
                ),
                Intent::Delete => (
                    &form.original,
                    "Delete scheduled task?",
                    "Confirm",
                    "Cancel",
                ),
                Intent::Run(_) => (&form.original, "Run this task once?", "Run now", "Cancel"),
                Intent::Toggle(true) => {
                    (&form.original, "Resume scheduled task?", "Resume", "Cancel")
                }
                Intent::Toggle(false) => {
                    (&form.original, "Pause scheduled task?", "Pause", "Cancel")
                }
            };
            children.push(heading("automation-dialog-title", title).height(32));
            children.push(document(
                "automation-review-detail",
                "Review scheduled task",
                record::task(
                    snapshot,
                    task,
                    Some(intent),
                    form.selected_thread().map(|binding| &binding.choice),
                ),
            ));
            (
                back,
                confirm,
                "automation-confirm",
                Edit::Confirm(form.id),
                true,
            )
        } else {
            children = form.fields();
            if cfg!(target_os = "macos") && height < 660. {
                let content = children.split_off(1);
                children.push(
                    column(content)
                        .gap(9)
                        .scroll_y("automation-fields", 485)
                        .scroll_label("Schedule details"),
                );
            }
            (
                "Cancel",
                "Review",
                "automation-review",
                Edit::Review,
                !form.checking && form.model_available(),
            )
        };
        if let Some(error) = form
            .access_error
            .as_ref()
            .or(form.error.as_ref())
            .filter(|_| !form.discard)
        {
            children.push(note("automation-form-error", error).height(42));
        } else if form.plan.is_none() && !form.discard {
            let hint = if !form.checking && !form.model_available() {
                "Select an available model before saving."
            } else if form.new {
                "Starts paused. Each event needs approval before it runs."
            } else {
                "Review the schedule and access before saving."
            };
            children.push(note("automation-form-hint", hint).height(38));
        }
        children.push(
            row([
                spacer(),
                button("automation-cancel", cancel, edit(Edit::Cancel))
                    .width(116)
                    .enabled(!form.saving),
                if matches!(form.plan, Some(Intent::Delete)) {
                    appearance::destructive(
                        key,
                        if form.saving { "Deleting…" } else { submit },
                        edit(event),
                    )
                } else {
                    let title = match (&form.plan, form.saving) {
                        (_, false) => submit,
                        (Some(Intent::Run(_)), true) => "Starting…",
                        _ => "Saving…",
                    };
                    button(key, title, edit(event))
                        .background(theme.selection)
                        .corner_radius(8)
                }
                .width(104)
                .enabled(enabled && !form.saving),
            ])
            .gap(8)
            .height(34),
        );
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(children)
                .gap(9)
                .padding(18)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        })
    }
}
