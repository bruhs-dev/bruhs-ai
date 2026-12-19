use super::*;
use bruhs_models::{
    agent::{model_label, PermissionMode},
    delivery::writer_catalog::WriterCatalog,
    logic::run_place::CLAUDE_EFFORTS,
    roles::{Role, RoleBook, RoleOverride, MAX_ROLES},
};
use std::sync::LazyLock;

pub(crate) const ROLE: Key = "settings-role";
pub(crate) const NEW: Key = "settings-role-new";
pub(crate) const DELETE: Key = "settings-role-delete";
pub(crate) const NAME: Key = "settings-role-name";
pub(crate) const USE_FOR: Key = "settings-role-use-for";
pub(crate) const MODEL: Key = "settings-role-model";
pub(crate) const EFFORT: Key = "settings-role-effort";
pub(crate) const ACCESS: Key = "settings-role-access";
pub(crate) const INSTRUCTIONS: Key = "settings-role-instructions";
pub(crate) const PROJECT: Key = "settings-role-project";
pub(crate) const PROJECT_MODEL: Key = "settings-role-project-model";
pub(crate) const PROJECT_EFFORT: Key = "settings-role-project-effort";
pub(crate) const PROJECT_ACCESS: Key = "settings-role-project-access";
pub(crate) const PROJECT_INSTRUCTIONS: Key = "settings-role-project-instructions";
pub(crate) const OPTIONS: Key = "settings-role-options";

const ROLE_ACCESS: [PermissionMode; 3] = [
    PermissionMode::Plan,
    PermissionMode::Default,
    PermissionMode::AcceptEdits,
];

static CATALOG: LazyLock<WriterCatalog> = LazyLock::new(WriterCatalog::saved_model_metadata);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Role,
    Model,
    Effort,
    Access,
    Project,
    ProjectModel,
    ProjectEffort,
    ProjectAccess,
}

impl Pick {
    pub(crate) fn key(self) -> Key {
        match self {
            Self::Role => ROLE,
            Self::Model => MODEL,
            Self::Effort => EFFORT,
            Self::Access => ACCESS,
            Self::Project => PROJECT,
            Self::ProjectModel => PROJECT_MODEL,
            Self::ProjectEffort => PROJECT_EFFORT,
            Self::ProjectAccess => PROJECT_ACCESS,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Role => "Role to edit",
            Self::Model => "Role model",
            Self::Effort => "Role effort",
            Self::Access => "Role access",
            Self::Project => "Project that overrides this role",
            Self::ProjectModel => "Role model in this project",
            Self::ProjectEffort => "Role effort in this project",
            Self::ProjectAccess => "Role access in this project",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Inherit,
    Role(String),
    Model(String),
    DefaultModel,
    Effort(&'static str),
    Access(PermissionMode),
    Project(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Text {
    Name,
    UseFor,
    Instructions,
    ProjectInstructions,
}

impl Text {
    fn index(self) -> usize {
        match self {
            Self::Name => 0,
            Self::UseFor => 1,
            Self::Instructions => 2,
            Self::ProjectInstructions => 3,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Change {
    New,
    Delete,
    Choose(Pick),
    Pick(u64),
    Dismiss,
    Edit(Text, String),
}

pub(crate) fn change(event: Change) -> Action {
    edit(Edit::Roles(event))
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    pub(crate) selected: Option<String>,
    pub(crate) project: String,
    pub(crate) choosing: Option<Pick>,
    drafts: [Option<String>; 4],
}

impl Editor {
    pub(crate) fn draft(&self, text: Text) -> Option<&str> {
        self.drafts[text.index()].as_deref()
    }

    pub(crate) fn role<'a>(&self, book: &'a RoleBook) -> Option<&'a Role> {
        let id = self.selected.as_deref()?;
        book.roles.iter().find(|role| role.id == id)
    }

    pub(crate) fn change<'a>(&self, book: &'a RoleBook) -> Option<&'a RoleOverride> {
        book.override_for(&self.project, self.selected.as_deref()?)
    }

    pub(crate) fn reopen(&mut self) {
        self.choosing = None;
        self.drafts = Default::default();
    }
}

pub(crate) fn thread_projects(sidebar: &Sidebar) -> Vec<String> {
    let mut names: Vec<String> = sidebar
        .threads
        .values()
        .map(|thread| sidebar.project_name(thread))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}

fn model_choices(inherit: &str, current: Option<&str>, default: &str) -> Vec<(Choice, String)> {
    let mut options = vec![(Choice::Inherit, inherit.to_owned())];
    options.extend(
        CATALOG
            .models
            .iter()
            .map(|model| (Choice::Model(model.id.clone()), model.label.clone())),
    );
    let listed = |id: &str| CATALOG.models.iter().any(|model| model.id == id);
    if let Some(id) = current.filter(|id| !listed(id)) {
        options.push((Choice::Model(id.to_owned()), model_label(id)));
    }
    if !listed(default) && current != Some(default) {
        options.push((
            Choice::DefaultModel,
            format!("Current default: {}", model_label(default)),
        ));
    }
    options
}

fn effort_choices(inherit: &str) -> Vec<(Choice, String)> {
    std::iter::once((Choice::Inherit, inherit.to_owned()))
        .chain(
            CLAUDE_EFFORTS
                .iter()
                .map(|&level| (Choice::Effort(level), level.to_owned())),
        )
        .collect()
}

fn access_choices(inherit: &str) -> Vec<(Choice, String)> {
    std::iter::once((Choice::Inherit, inherit.to_owned()))
        .chain(
            ROLE_ACCESS
                .iter()
                .map(|&mode| (Choice::Access(mode), mode.label().to_owned())),
        )
        .collect()
}

fn model_choice(value: Option<&String>) -> Choice {
    value.map_or(Choice::Inherit, |id| Choice::Model(id.clone()))
}

fn effort_choice(value: Option<&String>) -> Choice {
    value
        .and_then(|value| {
            CLAUDE_EFFORTS
                .iter()
                .find(|level| **level == value.as_str())
        })
        .map_or(Choice::Inherit, |level| Choice::Effort(level))
}

fn access_choice(value: Option<PermissionMode>) -> Choice {
    value.map_or(Choice::Inherit, Choice::Access)
}

impl Sidebar {
    pub(crate) fn role_book(&self) -> Option<&RoleBook> {
        self.live.as_ref().map(|live| &live.roles.book)
    }

    pub(crate) fn role_choices(&self, pick: Pick) -> (Vec<(Choice, String)>, Choice) {
        let Some(book) = self.role_book() else {
            return (Vec::new(), Choice::Inherit);
        };
        let editor = &self.dock.roles;
        let role = editor.role(book);
        let change = editor.change(book);
        let default = self.models.initial.id.as_str();
        match pick {
            Pick::Role => (
                std::iter::once((Choice::Inherit, "Choose a role".to_owned()))
                    .chain(
                        book.roles
                            .iter()
                            .map(|role| (Choice::Role(role.id.clone()), role.name.clone())),
                    )
                    .collect(),
                role.map_or(Choice::Inherit, |role| Choice::Role(role.id.clone())),
            ),
            Pick::Model => (
                model_choices(
                    "The sender's model",
                    role.and_then(|role| role.model.as_deref()),
                    default,
                ),
                model_choice(role.and_then(|role| role.model.as_ref())),
            ),
            Pick::Effort => (
                effort_choices("Your default"),
                effort_choice(role.and_then(|role| role.effort.as_ref())),
            ),
            Pick::Access => (
                access_choices("Your access mode"),
                access_choice(role.and_then(|role| role.access)),
            ),
            Pick::Project => (
                std::iter::once((Choice::Inherit, "No project".to_owned()))
                    .chain(
                        thread_projects(self)
                            .into_iter()
                            .map(|name| (Choice::Project(name.clone()), name)),
                    )
                    .collect(),
                if editor.project.is_empty() {
                    Choice::Inherit
                } else {
                    Choice::Project(editor.project.clone())
                },
            ),
            Pick::ProjectModel => (
                model_choices(
                    "Same as the role",
                    change.and_then(|change| change.model.as_deref()),
                    default,
                ),
                model_choice(change.and_then(|change| change.model.as_ref())),
            ),
            Pick::ProjectEffort => (
                effort_choices("Same as the role"),
                effort_choice(change.and_then(|change| change.effort.as_ref())),
            ),
            Pick::ProjectAccess => (
                access_choices("Same as the role"),
                access_choice(change.and_then(|change| change.access)),
            ),
        }
    }

    pub(crate) fn role_caption(&self, pick: Pick) -> String {
        let (options, chosen) = self.role_choices(pick);
        options
            .into_iter()
            .find(|(choice, _)| *choice == chosen)
            .map(|(_, label)| label)
            .unwrap_or_default()
    }

    pub(crate) fn roles_full(&self) -> bool {
        self.role_book()
            .is_some_and(|book| book.roles.len() >= MAX_ROLES)
    }

    fn roles_changed(&mut self, cx: &mut Context<Action>) {
        self.resolve_roles();
        self.schedule_checkpoint(cx, false);
    }

    fn edit_role(&mut self, cx: &mut Context<Action>, change: impl FnOnce(&mut Role)) {
        let Some(id) = self.dock.roles.selected.clone() else {
            return;
        };
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let before = live.roles.book.clone();
        live.roles.book.update(&id, change);
        if live.roles.book != before {
            self.roles_changed(cx);
        }
    }

    fn edit_override(&mut self, cx: &mut Context<Action>, change: impl FnOnce(&mut RoleOverride)) {
        let Some(id) = self.dock.roles.selected.clone() else {
            return;
        };
        let project = self.dock.roles.project.clone();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let before = live.roles.book.clone();
        live.roles.book.update_override(&project, &id, change);
        if live.roles.book != before {
            live.roles.overridden.insert(project);
            self.roles_changed(cx);
        }
    }

    fn select_role(&mut self, id: Option<String>) {
        let editor = &mut self.dock.roles;
        editor.selected = id;
        editor.drafts = Default::default();
    }

    pub(super) fn roles_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        if !self.dock.settings.providers
            || !matches!(self.dock.overlay, Overlay::Settings(_))
            || self.live.is_none()
        {
            return;
        }
        match event {
            Change::New => {
                let added = self
                    .live
                    .as_mut()
                    .and_then(|live| live.roles.book.add("New role"));
                if let Some(id) = added {
                    self.dock.roles.choosing = None;
                    self.roles_changed(cx);
                    self.select_role(Some(id));
                    let length = self
                        .role_book()
                        .and_then(|book| self.dock.roles.role(book))
                        .map_or(0, |role| role.name.len());
                    cx.focus_selection(NAME, 0..length);
                }
            }
            Change::Delete => {
                let Some(id) = self.dock.roles.selected.clone() else {
                    return;
                };
                self.dock.roles.choosing = None;
                if self
                    .live
                    .as_mut()
                    .is_some_and(|live| live.roles.book.remove(&id))
                {
                    self.roles_changed(cx);
                }
                self.select_role(None);
                cx.focus(NEW);
            }
            Change::Choose(pick) => {
                let editor = &mut self.dock.roles;
                if editor.choosing == Some(pick) {
                    editor.choosing = None;
                    cx.focus(pick.key());
                    return;
                }
                editor.choosing = Some(pick);
                let (options, chosen) = self.role_choices(pick);
                let selected = options
                    .iter()
                    .position(|(choice, _)| *choice == chosen)
                    .and_then(|index| u64::try_from(index).ok())
                    .unwrap_or_default();
                cx.select(OPTIONS, selected);
                cx.focus(OPTIONS);
            }
            Change::Dismiss => {
                if let Some(pick) = self.dock.roles.choosing.take() {
                    cx.focus(pick.key());
                }
            }
            Change::Pick(index) => {
                let Some(pick) = self.dock.roles.choosing else {
                    return;
                };
                let (options, _) = self.role_choices(pick);
                self.dock.roles.choosing = None;
                cx.focus(pick.key());
                if let Some((choice, _)) = usize::try_from(index)
                    .ok()
                    .and_then(|index| options.into_iter().nth(index))
                {
                    self.choose_role_option(pick, choice, cx);
                }
            }
            Change::Edit(text, value) => {
                self.dock.roles.drafts[text.index()] = Some(value.clone());
                match text {
                    Text::Name => self.edit_role(cx, |role| role.name = value),
                    Text::UseFor => self.edit_role(cx, |role| role.use_for = value),
                    Text::Instructions => self.edit_role(cx, |role| role.instructions = value),
                    Text::ProjectInstructions => {
                        self.edit_override(cx, |change| change.instructions = Some(value));
                    }
                }
            }
        }
    }

    fn choose_role_option(&mut self, pick: Pick, choice: Choice, cx: &mut Context<Action>) {
        let model = match &choice {
            Choice::Model(id) => Some(id.clone()),
            Choice::DefaultModel => Some(self.models.initial.id.clone()),
            _ => None,
        };
        let effort = match choice {
            Choice::Effort(level) => Some(level.to_owned()),
            _ => None,
        };
        let access = match choice {
            Choice::Access(mode) => Some(mode),
            _ => None,
        };
        match pick {
            Pick::Role => {
                let id = match choice {
                    Choice::Role(id) => Some(id),
                    _ => None,
                };
                self.select_role(id);
            }
            Pick::Model => self.edit_role(cx, |role| role.model = model),
            Pick::Effort => self.edit_role(cx, |role| role.effort = effort),
            Pick::Access => self.edit_role(cx, |role| role.access = access),
            Pick::Project => {
                self.dock.roles.project = match choice {
                    Choice::Project(name) => name,
                    _ => String::new(),
                };
                self.dock.roles.drafts[Text::ProjectInstructions.index()] = None;
            }
            Pick::ProjectModel => self.edit_override(cx, |change| change.model = model),
            Pick::ProjectEffort => self.edit_override(cx, |change| change.effort = effort),
            Pick::ProjectAccess => self.edit_override(cx, |change| change.access = access),
        }
    }
}
