use super::*;
use peel::input;
use std::{path::Path, time::Duration};

const OPEN: Key = "automation-thread";
const QUERY: Key = "automation-thread-query";
const LIST: Key = "automation-threads";
const LOAD: Key = "automation-load-threads";

fn edit_thread(change: Change) -> Action {
    edit(Edit::Thread(change))
}

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Query(String),
    Search(u64),
    Loaded(u64, Result<Arc<[TaskThreadChoice]>, String>),
    Pick(u64),
    Clear,
}

pub(super) struct Picker {
    request: u64,
    query: String,
    result: Option<Result<Arc<[TaskThreadChoice]>, String>>,
}

pub(super) struct Binding {
    pub choice: TaskThreadChoice,
    query: String,
    agent: ReactiveAgent,
}

fn search(
    host: &dyn AutomationHost,
    project: &str,
    query: &str,
) -> Result<Arc<[TaskThreadChoice]>, String> {
    if !Path::new(project).is_absolute() || !host.trusted(project) {
        return Err("Choose a trusted project before searching threads.".into());
    }
    let choices = host.task_threads(project, query)?;
    let mut ids = std::collections::HashSet::new();
    for choice in &choices {
        if !ids.insert(choice.thread_id.as_str())
            || bruhs_models::ids::validate_id(&choice.agent_id).is_err()
            || choice.title.chars().any(char::is_control)
            || choice.checkout.validate().is_err()
        {
            return Err(
                "The service returned ambiguous thread details. Refresh and try again.".into(),
            );
        }
    }
    Ok(choices.into())
}

pub(super) fn title(choice: &TaskThreadChoice) -> &str {
    if choice.title.trim().is_empty() {
        "Untitled thread"
    } else {
        &choice.title
    }
}

impl Binding {
    fn resolve(
        snapshot: &ReactiveSnapshot,
        project: &str,
        choice: &TaskThreadChoice,
    ) -> Result<ReactiveAgent, String> {
        let conflict = "The thread or its agent changed. Refresh before selecting it.";
        let saved = snapshot.agents.iter().find(|a| a.id == choice.agent_id);
        if saved.is_some_and(|agent| agent.project_path != project) {
            return Err(conflict.into());
        }
        if let Some(model) = &choice.desktop_model {
            if choice.thread_id.as_str() != choice.agent_id || choice.agent_model.is_some() {
                return Err(conflict.into());
            }
            if let Some(agent) = saved {
                let mut agent = agent.clone();
                agent.model.clone_from(model);
                return Ok(agent);
            }
            return Ok(ReactiveAgent {
                id: choice.agent_id.clone(),
                name: title(choice).to_owned(),
                instructions: "Continue the selected desktop conversation.".into(),
                memory: String::new(),
                project_path: project.to_owned(),
                model: model.clone(),
                enabled: false,
            });
        }
        saved
            .filter(|agent| {
                choice
                    .agent_model
                    .as_ref()
                    .is_none_or(|m| m == &agent.model)
            })
            .cloned()
            .ok_or_else(|| conflict.to_owned())
    }

    pub(super) fn apply(&self, task: &mut AutomationSetup, prompt: &str) {
        task.agent.clone_from(&self.agent);
        task.subscription.agent_id.clone_from(&self.agent.id);
        task.subscription
            .task_checkout
            .clone_from(&self.choice.checkout);
        let instructions = &mut task.subscription.instructions;
        if instructions.trim().is_empty() || instructions.as_str() == prompt {
            prompt.clone_into(instructions);
        } else {
            instructions.insert_str(0, &format!("{prompt}\n\n"));
        }
    }

    pub(super) fn recheck(
        &self,
        host: &dyn AutomationHost,
        before: &ReactiveSnapshot,
        current: &ReactiveSnapshot,
        task: &AutomationSetup,
    ) -> Result<TaskDestinationEdit, String> {
        let project = &task.agent.project_path;
        let id = &task.agent.id;
        let model = &task.agent.model;
        let owner = |s: &ReactiveSnapshot| s.agents.iter().position(|a| &a.id == id);
        let unchanged = match (owner(before), owner(current)) {
            (Some(i), Some(j)) => {
                before.agents[i] == current.agents[j]
                    && service::same_owner(before, current, &before.agents[i])
            }
            (None, None) => !before
                .bruhs
                .iter()
                .chain(&current.bruhs)
                .any(|b| &b.agent_id == id),
            _ => false,
        };
        if before.selected_task_threads.is_none()
            || current.selected_task_threads.is_none()
            || !unchanged
            || !task.subscription.task_conversation.has_destination()
            || task.subscription.task_checkout != self.choice.checkout
            || task.subscription.agent_id != *id
            || task.agent != self.agent
            || Self::resolve(current, project, &self.choice)? != task.agent
            || bruhs_models::crew::agent_run_level(Some(before), id, model)
                != bruhs_models::crew::agent_run_level(Some(current), id, model)
            || !search(host, project, &self.query)?.contains(&self.choice)
        {
            return Err("The selected thread changed. Refresh before saving.".into());
        }
        let thread_id = self.choice.thread_id.clone();
        Ok(if self.choice.desktop_model.is_some() {
            TaskDestinationEdit::Desktop { thread_id }
        } else {
            TaskDestinationEdit::Existing { thread_id }
        })
    }
}

impl Editor {
    pub(super) fn can_pick_thread(&self) -> bool {
        self.threads_available && self.destination.has_destination()
    }

    pub(super) fn selected_thread(&self) -> Option<&Arc<Binding>> {
        self.thread.as_ref().filter(|_| self.can_pick_thread())
    }

    pub(super) fn model_available(&self) -> bool {
        self.models
            .iter()
            .any(|model| model == self.selected_model())
    }

    pub(super) fn selected_model(&self) -> &str {
        self.selected_thread()
            .map_or(&self.model, |binding| &binding.agent.model)
    }

    pub(super) fn thread_fields(&self, children: &mut Vec<View<Action>>) {
        let label = self
            .selected_thread()
            .map_or("First run creates the thread", |binding| {
                title(&binding.choice)
            });
        children
            .push(button(OPEN, format!("Thread · {label}"), edit_thread(Change::Open)).height(32));
        if let Some(binding) = self.selected_thread() {
            let summary = bruhs_ui::calendar::schedule::workspace_summary(&binding.choice.checkout);
            children.push(
                view::note(
                    "automation-thread-workspace",
                    format!("Thread workspace · {summary}"),
                )
                .height(38),
            );
        }
    }
}

impl Picker {
    pub(super) fn dialog(&self, bounds: Rect, selected: bool) -> Dialog<Action> {
        let width = (bounds.width - 24.).clamp(0., 560.);
        let height = (bounds.height - 24.).clamp(0., 420.);
        let cancel = edit(Edit::Cancel);
        let mut children =
            vec![heading("automation-thread-title", "Destination thread").height(28)];
        let field = input(QUERY, "Search project threads", &self.query, |text| {
            edit_thread(Change::Query(text))
        })
        .on_cancel(cancel.clone());
        match &self.result {
            Some(Ok(choices)) if !choices.is_empty() => {
                let rows = Rows::new((self.request..).zip(choices.iter()).map(|(id, choice)| {
                    let model = choice
                        .desktop_model
                        .as_ref()
                        .or(choice.agent_model.as_ref());
                    let workspace =
                        bruhs_ui::calendar::schedule::workspace_summary(&choice.checkout);
                    Item::new(id, title(choice).to_owned()).detail(
                        model.map_or_else(|| workspace.clone(), |m| format!("{m} · {workspace}")),
                    )
                }))
                .expect("distinct thread rows");
                children.push(field.navigates(LIST).height(34));
                children.push(
                    list_box(LIST, "Project threads", rows, |id| {
                        edit_thread(Change::Pick(id))
                    })
                    .initial_selection(self.request)
                    .wrap_navigation(),
                );
            }
            result => {
                children.push(field.height(34));
                let message = match result {
                    None => "Searching threads…",
                    Some(Ok(_)) => "No threads found.",
                    Some(Err(message)) => message.as_str(),
                };
                children.push(view::note("automation-thread-status", message));
            }
        }
        let mut actions = vec![];
        if selected {
            actions.push(
                button(
                    "automation-thread-clear",
                    "Create on first run",
                    edit_thread(Change::Clear),
                )
                .width(185),
            );
        }
        actions.push(spacer());
        actions.push(button("automation-thread-cancel", "Cancel", cancel.clone()).width(96));
        children.push(row(actions).height(32));
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(children)
                .gap(9)
                .padding(18)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss: cancel,
        }
    }
}

impl Automations {
    pub(super) fn thread_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        let (Some(form), Some(snapshot), Some(host)) = (
            &mut self.editor,
            self.data.remote.as_ref(),
            self.host.clone(),
        ) else {
            return;
        };
        if !form.can_pick_thread()
            || form.saving
            || form.discard
            || form.plan.is_some()
            || self.routine.is_some()
        {
            return;
        }
        if matches!(event, Edit::Thread(Change::Open)) && form.thread_picker.is_none() {
            self.sequence += 1;
            form.thread_picker = Some(Picker {
                request: self.sequence,
                query: String::new(),
                result: None,
            });
            cx.focus(QUERY);
        }
        let Some(picker) = &mut form.thread_picker else {
            return;
        };
        match event {
            Edit::Thread(Change::Query(text)) => {
                self.sequence += 1;
                picker.request = self.sequence;
                picker.query = text;
                picker.result = None;
                cx.after(
                    LOAD,
                    Duration::from_millis(100),
                    edit_thread(Change::Search(picker.request)),
                );
                return;
            }
            Edit::Thread(Change::Search(request)) if request != picker.request => return,
            Edit::Thread(Change::Open | Change::Search(_)) if picker.result.is_none() => {
                let project = form.original.agent.project_path.clone();
                let query = picker.query.clone();
                let request = picker.request;
                cx.latest(LOAD, move || {
                    edit_thread(Change::Loaded(
                        request,
                        search(host.as_ref(), &project, &query),
                    ))
                });
                return;
            }
            Edit::Thread(Change::Loaded(request, result))
                if picker.request == request && picker.result.is_none() =>
            {
                if let Ok(choices) = &result {
                    self.sequence += choices.len() as u64;
                    if !choices.is_empty() {
                        cx.select(LIST, request);
                    }
                }
                picker.result = Some(result);
                return;
            }
            Edit::Thread(Change::Pick(id)) => {
                let Some(Ok(choices)) = &picker.result else {
                    return;
                };
                let Some(choice) = id
                    .checked_sub(picker.request)
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| choices.get(i))
                else {
                    return;
                };
                match Binding::resolve(snapshot, &form.original.agent.project_path, choice) {
                    Ok(agent) => {
                        form.thread = Some(Arc::new(Binding {
                            choice: choice.clone(),
                            query: picker.query.clone(),
                            agent,
                        }));
                        form.dirty = true;
                        form.error = None;
                    }
                    Err(error) => {
                        picker.result = Some(Err(error));
                        return;
                    }
                }
            }
            Edit::Thread(Change::Clear) if form.thread.is_some() => {
                form.thread = None;
                form.dirty = true;
                form.error = None;
            }
            Edit::Cancel => {}
            _ => return,
        }
        cx.cancel(LOAD);
        form.thread_picker = None;
        cx.focus(OPEN);
    }
}
