//! Repository grouping is a display preference. Commands keep their physical checkout.
use super::*;
use bruhs_core::git::ProjectIdentity;
use futures_util::{stream, StreamExt};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    RepositoryPath,
    Separate,
    #[default]
    #[serde(other)]
    Repository,
}

impl Mode {
    fn choice(self) -> (&'static str, &'static str) {
        match self {
            Self::Repository => ("repository", "Group by repository"),
            Self::RepositoryPath => ("repository_path", "Group by repository path"),
            Self::Separate => ("separate", "Keep separate"),
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub mode: Mode,
    overrides: BTreeMap<String, Mode>,
}

impl Preferences {
    pub(super) fn is_default(&self) -> bool {
        self == &Self::default()
    }
    pub(super) fn forget_checkout(&mut self, path: &str) {
        self.overrides.remove(path);
    }
    pub(super) fn forget_host(&mut self, host: bruhs_models::Uuid) {
        let prefix = format!("linked:{host}:");
        self.overrides
            .retain(|scope, _| !scope.starts_with(&prefix));
    }

    fn effective(&self, path: &str) -> Mode {
        self.overrides.get(path).copied().unwrap_or(self.mode)
    }
}

#[derive(Default)]
pub(super) struct Identities {
    values: BTreeMap<String, ProjectIdentity>,
    checked: BTreeMap<String, Instant>,
}

#[derive(Clone, Debug)]
pub(super) struct Member {
    pub host: Option<bruhs_models::Uuid>,
    pub environment: String,
    pub path: String,
    pub name: String,
    pub has_custom_name: bool,
}

impl Member {
    pub(super) fn scope(&self) -> String {
        match self.host {
            Some(id) => format!("linked:{id}:{}", self.path),
            None => self.path.clone(),
        }
    }
    pub(super) fn row_id(&self) -> String {
        format!("linked-checkout-{}", element_key(&self.scope()))
    }
}

pub(super) struct Group {
    pub key: String,
    pub members: Vec<Member>,
    pub label: String,
}

impl Workspace {
    pub(super) fn project_prompt_repository(
        &self,
        path: &str,
    ) -> Option<bruhs_models::logic::app_link::PromptRepository> {
        let identity = self.project_identities.values.get(path)?;
        bruhs_models::logic::app_link::PromptRepository::from_remote_identity(&identity.repository)
    }

    pub(super) fn refresh_project_identities(&mut self, cx: &mut Context<'_, Self>) {
        let now = Instant::now();
        let mut paths: BTreeSet<_> = self.listed_projects().into_iter().map(|p| p.path).collect();
        paths.extend(
            self.threads
                .iter()
                .map(|t| labs::folder(t, cx))
                .filter(|p| !p.is_empty())
                .map(str::to_owned),
        );
        paths.retain(|path| {
            self.project_identities
                .checked
                .get(path)
                .is_none_or(|last| now.duration_since(*last) >= Duration::from_secs(30))
        });
        if paths.is_empty() {
            return;
        }
        for path in &paths {
            self.project_identities.checked.insert(path.clone(), now);
        }
        let read = crate::app_state::spawn_tokio(cx, async move {
            stream::iter(paths)
                .map(|path| async move {
                    let identity = bruhs_core::git::project_identity(Path::new(&path)).await;
                    (path, identity)
                })
                .buffer_unordered(4)
                .collect::<Vec<_>>()
                .await
        });
        cx.spawn(async move |this, cx| {
            let results = read.await;
            let _ = this.update(cx, |this, cx| {
                for (path, identity) in results {
                    if this.project_identities.checked.get(&path) != Some(&now) {
                        continue;
                    }
                    if let Some(identity) = identity {
                        this.project_identities.values.insert(path, identity);
                    } else {
                        this.project_identities.values.remove(&path);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn project_group_key(&self, path: &str) -> String {
        self.checkout_group_key(path, None, self.project_identities.values.get(path))
    }

    fn checkout_group_key(
        &self,
        scope: &str,
        host: Option<bruhs_models::Uuid>,
        identity: Option<&ProjectIdentity>,
    ) -> String {
        let mode = self.project_list.grouping.effective(scope);
        if let Some(repo) = identity.filter(|_| mode != Mode::Separate) {
            let relative = if mode == Mode::RepositoryPath {
                repo.relative_path.as_str()
            } else {
                ""
            };
            // Include the length so repository URLs with punctuation cannot collide with subpaths.
            let namespace = host
                .filter(|_| !repo.repository.starts_with("remote:"))
                .map(|id| format!("linked:{id}:"))
                .unwrap_or_default();
            return format!(
                "{namespace}repo:{}:{}{}",
                repo.repository.len(),
                repo.repository,
                relative
            );
        }
        scope.to_owned()
    }

    pub(super) fn group_label(&self, path: &str) -> Option<String> {
        self.project_identities.values.get(path).map(|repo| {
            if self.project_list.grouping.effective(path) == Mode::RepositoryPath
                && !repo.relative_path.is_empty()
            {
                format!("{}/{}", repo.label, repo.relative_path)
            } else {
                repo.label.clone()
            }
        })
    }

    pub(super) fn grouped_projects(&self) -> Vec<Group> {
        self.checkout_groups(true)
    }

    pub(super) fn checkout_groups(&self, include_linked: bool) -> Vec<Group> {
        let mut indices = BTreeMap::<String, usize>::new();
        let mut groups = Vec::<Group>::new();
        let mut add = |member: Member, identity: Option<&ProjectIdentity>| {
            let scope = member.scope();
            let key = self.checkout_group_key(&scope, member.host, identity);
            if let Some(index) = indices.get(&key) {
                groups[*index].members.push(member);
                return;
            }
            let label = match identity {
                Some(repo)
                    if self.project_list.grouping.effective(&scope) == Mode::RepositoryPath
                        && !repo.relative_path.is_empty() =>
                {
                    format!("{}/{}", repo.label, repo.relative_path)
                }
                Some(repo) => repo.label.clone(),
                None => member.name.clone(),
            };
            indices.insert(key.clone(), groups.len());
            groups.push(Group {
                key,
                label,
                members: vec![member],
            });
        };
        for project in self.listed_projects() {
            let identity = self.project_identities.values.get(&project.path);
            let title = self.project_list.title(&project.path);
            add(
                Member {
                    host: None,
                    environment: "This machine".into(),
                    path: project.path,
                    name: project.name,
                    has_custom_name: title.is_some(),
                },
                identity,
            );
        }
        if include_linked {
            for (id, environment, checkout) in self.linked_projects.checkouts() {
                add(
                    Member {
                        host: Some(id),
                        environment,
                        path: checkout.path.clone(),
                        name: checkout.name.clone(),
                        has_custom_name: checkout.title.is_some(),
                    },
                    checkout.identity.as_ref(),
                );
            }
        }
        for group in &mut groups {
            if let Some(named) = group.members.iter().find(|p| p.has_custom_name) {
                group.label.clone_from(&named.name);
            }
        }
        groups
    }

    pub(super) fn project_grouping_override_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let id = "settings-project-grouping-override";
        let scope = &self.settings_project_scope;
        let (toggle, select) = self.settings_dropdown_handlers(id, cx);
        let control = self.checkout_rule_control(
            id,
            scope,
            &format!("Grouping rule for {scope}"),
            self.settings_listbox(id),
            toggle,
            select,
        );
        self.settings_row(
            "settings-project-grouping-override-row",
            "Project grouping",
            "",
            control,
        )
    }

    pub(super) fn checkout_rule_control(
        &self,
        id: impl Into<SharedString>,
        scope: &str,
        label: &str,
        listbox: Listbox,
        toggle: ToggleHandler,
        select: SelectHandler,
    ) -> AnyElement {
        let prefs = &self.project_list.grouping;
        let saved = prefs.overrides.get(scope);
        let value = saved.map_or("inherit", |mode| mode.choice().0);
        let options = [
            ("inherit", "Use global default"),
            Mode::Repository.choice(),
            Mode::RepositoryPath.choice(),
            Mode::Separate.choice(),
        ]
        .into_iter()
        .map(|(value, label)| DropdownOption {
            value: value.into(),
            label: label.into(),
            description: None,
        })
        .collect();
        let mut control = bruhs_ui::dropdown::Dropdown::new(
            id,
            label,
            value,
            vec![DropdownGroup {
                label: None,
                mark: None,
                options,
            }],
            listbox,
            toggle,
            select,
        );
        if saved.is_none() {
            control = control.selection_label(format!("Default ({})", prefs.mode.choice().1), None);
        }
        div()
            .w(bruhs_ui::zoom::px(320.))
            .max_w_full()
            .min_w_0()
            .child(control)
            .into_any_element()
    }

    pub(super) fn set_grouping_override(&mut self, value: &str, cx: &mut Context<'_, Self>) {
        self.set_checkout_grouping(self.settings_project_scope.clone(), value, cx);
    }
    pub(super) fn set_checkout_grouping(
        &mut self,
        scope: String,
        value: &str,
        cx: &mut Context<'_, Self>,
    ) {
        if scope.is_empty() {
            return;
        }
        let mode = match value {
            "inherit" => None,
            "repository" => Some(Mode::Repository),
            "repository_path" => Some(Mode::RepositoryPath),
            "separate" => Some(Mode::Separate),
            _ => return,
        };
        if let Some(mode) = mode {
            self.project_list.grouping.overrides.insert(scope, mode);
        } else {
            self.project_list.grouping.overrides.remove(&scope);
        }
        self.persist_and_notify(cx);
    }
}

#[cfg(test)]
mod tests;
