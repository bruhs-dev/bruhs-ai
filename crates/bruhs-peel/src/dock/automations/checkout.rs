use super::*;
use bruhs_ui::calendar::schedule::{workspace_summary, DEDICATED, PROJECT};
use peel::input;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Location {
    Dedicated,
    Shared,
    Existing,
}

#[derive(Clone)]
pub(crate) enum Change {
    Select(Location),
    Base(String),
    Path(String),
    Remote,
}

pub(super) struct Workspace {
    selected: Location,
    base: String,
    path: String,
    remote: bool,
}

impl Workspace {
    pub(super) fn dedicated(&self) -> bool {
        self.selected == Location::Dedicated
    }

    pub(super) fn new(saved: &TaskCheckout) -> Self {
        let (selected, base, path, remote) = match saved {
            TaskCheckout::Project => (Location::Shared, "main", "", true),
            TaskCheckout::Existing { path } => (Location::Existing, "main", path.as_str(), true),
            TaskCheckout::Worktree {
                base_branch,
                start_from_remote,
            } => (
                Location::Dedicated,
                base_branch.as_str(),
                "",
                *start_from_remote,
            ),
        };
        Self {
            selected,
            base: base.into(),
            path: path.into(),
            remote,
        }
    }

    pub(super) fn build(&self) -> Result<TaskCheckout, String> {
        let checkout = match self.selected {
            Location::Shared => TaskCheckout::Project,
            Location::Existing => TaskCheckout::Existing {
                path: self.path.trim().into(),
            },
            Location::Dedicated => TaskCheckout::Worktree {
                base_branch: self.base.trim().into(),
                start_from_remote: self.remote,
            },
        };
        checkout.validate()?;
        Ok(checkout)
    }
}

impl Editor {
    pub(super) fn change_workspace(&mut self, action: Change) {
        if self.destination.is_agent() {
            return;
        }
        let Some(workspace) = &mut self.workspace else {
            return;
        };
        match action {
            Change::Select(value) if value != workspace.selected => workspace.selected = value,
            Change::Path(path) if workspace.selected == Location::Existing => workspace.path = path,
            Change::Base(base) if workspace.selected == Location::Dedicated => {
                workspace.base = base
            }
            Change::Remote if workspace.selected == Location::Dedicated => {
                workspace.remote = !workspace.remote
            }
            _ => return,
        }
        self.dirty = true;
        self.error = None;
    }

    pub(super) fn workspace_fields(&self, children: &mut Vec<View<Action>>) {
        let Some(workspace) = &self.workspace else {
            children.push(
                view::note(
                    "automation-workspace-fixed",
                    format!(
                        "Task workspace · {}",
                        workspace_summary(&self.original.subscription.task_checkout)
                    ),
                )
                .height(38),
            );
            return;
        };
        let choices = [
            (
                Location::Dedicated,
                "automation-checkout-worktree",
                DEDICATED,
            ),
            (Location::Shared, "automation-checkout-project", PROJECT),
            (
                Location::Existing,
                "automation-checkout-existing",
                "Checkout by path",
            ),
        ];
        children.push(view::note("automation-workspace-label", "Task workspace").height(20));
        children.push(
            row(choices.into_iter().map(|(location, key, title)| {
                let selected = workspace.selected == location;
                let control = button(key, title, edit(Edit::Workspace(Change::Select(location))))
                    .radio_group("automation-workspace", selected);
                if selected {
                    control
                        .background(appearance::theme().selection)
                        .corner_radius(7)
                } else {
                    control
                }
            }))
            .gap(5)
            .height(32)
            .accessibility_group("automation-checkouts", "Task workspace"),
        );
        let details = match workspace.selected {
            Location::Dedicated => row([
                button(
                    branches::OPEN,
                    "Choose base branch",
                    edit(Edit::Branch(branches::Change::Open)),
                )
                .width(198),
                input("automation-base", "Base branch", &workspace.base, |text| {
                    edit(Edit::Workspace(Change::Base(text)))
                })
                .control_style(ControlStyle {
                    tab_moves_focus: true,
                    ..Default::default()
                }),
                button(
                    "automation-prefer-remote",
                    if workspace.remote {
                        "✓ Prefer remote"
                    } else {
                        "Prefer remote"
                    },
                    edit(Edit::Workspace(Change::Remote)),
                )
                .control_style(ControlStyle {
                    accessibility_label: Some("Prefer remote for new branches".into()),
                    ..Default::default()
                })
                .checked(workspace.remote)
                .width(160),
            ])
            .gap(6)
            .center_items(),
            Location::Shared => {
                view::note("automation-shared", "Run directly in the project folder.")
            }
            Location::Existing => row([
                view::note("automation-path-label", "Checkout path").width(116),
                input(
                    "automation-path",
                    "Checkout path",
                    &workspace.path,
                    |text| edit(Edit::Workspace(Change::Path(text))),
                )
                .control_style(ControlStyle {
                    tab_moves_focus: true,
                    ..Default::default()
                }),
            ])
            .gap(6)
            .center_items(),
        };
        children.push(details.height(34));
    }
}
