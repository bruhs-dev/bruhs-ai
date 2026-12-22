use super::*;
use peel::input;

const LOAD: Key = "automation-load-branches";
const LIST: Key = "automation-branches";
const QUERY: Key = "automation-search-base";
pub(super) const OPEN: Key = "automation-choose-base";

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Loaded(u64, Result<Arc<Vec<String>>, String>),
    Query(String),
    Pick(u64),
}

pub(super) struct Picker {
    request: u64,
    query: String,
    result: Option<Result<Arc<Vec<String>>, String>>,
    rows: Rows,
}

impl Picker {
    fn filter(&mut self, cx: &mut Context<Action>) {
        let Some(Ok(names)) = &self.result else {
            return;
        };
        let needle = self.query.to_lowercase();
        self.rows = Rows::new(
            names
                .iter()
                .enumerate()
                .filter(|(_, name)| name.to_lowercase().contains(&needle))
                .map(|(index, name)| Item::new(self.request + index as u64, name.clone())),
        )
        .expect("unique branch positions");
        if let Some(first) = self.rows.items().first() {
            cx.select(LIST, first.id);
        }
    }

    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 24.).clamp(0., 560.);
        let height = (bounds.height - 24.).clamp(0., 420.);
        let cancel = edit(Edit::Cancel);
        let field = input(QUERY, "Search base branches", &self.query, |value| {
            edit(Edit::Branch(Change::Query(value)))
        })
        .on_cancel(cancel.clone());
        let mut children =
            vec![heading("automation-branch-title", "Choose base branch").height(28)];
        let message = match &self.result {
            None => Some("Loading branches…"),
            Some(Err(message)) => Some(message.as_str()),
            Some(Ok(names)) if names.is_empty() => {
                Some("The host listed no branches. Enter the base branch in the task editor.")
            }
            Some(Ok(_)) if self.rows.items().is_empty() => {
                Some("No branch matches this search. Try a shorter name.")
            }
            _ => None,
        };
        if let Some(message) = message {
            children.push(field.height(34));
            children.push(view::note("automation-branch-status", message));
        } else {
            children.push(field.navigates(LIST).height(34));

            children.push(
                list_box(LIST, "Base branches", self.rows.clone(), |id| {
                    edit(Edit::Branch(Change::Pick(id)))
                })
                .initial_selection(self.rows.items()[0].id)
                .wrap_navigation(),
            );
        }
        children.push(
            row([
                spacer(),
                button("automation-branch-cancel", "Cancel", cancel.clone()).width(96),
            ])
            .height(32),
        );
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
    pub(super) fn branch_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        let Some(form) = &mut self.editor else { return };
        if form.destination.is_agent()
            || form.selected_thread().is_some()
            || form.saving
            || form.discard
            || form.plan.is_some()
            || !form
                .workspace
                .as_ref()
                .is_some_and(checkout::Workspace::dedicated)
        {
            return;
        }
        if matches!(event, Edit::Branch(Change::Open)) && form.branches.is_none() {
            let Some(host) = self.host.clone() else {
                return;
            };
            let project = form.original.agent.project_path.clone();
            let owner = self.routine.clone();
            self.sequence += 1;
            let request = self.sequence;
            form.branches = Some(Picker {
                request,
                query: String::new(),
                result: None,
                rows: Rows::default(),
            });
            cx.focus(QUERY);
            cx.latest(LOAD, move || {
                let trusted = owner.as_ref().map_or_else(
                    || host.trusted(&project),
                    |agent| agent.project_path == project && host.trusted_bruh(&agent.id, &project),
                );
                let result = if std::path::Path::new(&project).is_absolute() && trusted {
                    host.base_branches(&project).map(Arc::new)
                } else {
                    Err("Choose a trusted project folder before loading branches.".into())
                };
                edit(Edit::Branch(Change::Loaded(request, result)))
            });
            return;
        }
        let Some(picker) = &mut form.branches else {
            return;
        };
        match event {
            Edit::Cancel => {
                cx.cancel(LOAD);
                form.branches = None;
                cx.focus(OPEN);
            }
            Edit::Branch(Change::Loaded(request, result))
                if request == picker.request && picker.result.is_none() =>
            {
                if let Ok(names) = &result {
                    self.sequence += names.len() as u64;
                }
                picker.result = Some(result);
                picker.filter(cx);
            }
            Edit::Branch(Change::Query(text)) => {
                picker.query = text;
                picker.filter(cx);
            }
            Edit::Branch(Change::Pick(id)) => {
                let Some(item) = picker.rows.items().iter().find(|row| row.id == id) else {
                    return;
                };
                let base = item.label.to_string();
                form.branches = None;
                form.change_workspace(checkout::Change::Base(base));
                cx.focus("automation-base");
            }
            _ => {}
        }
    }
}
