#[cfg(target_os = "ios")]
mod phone;
use super::*;
use bruhs_models::logic::app_link::{
    parse_prompt_link, LinkedPrompt, PromptDestination, PromptPullRequest, PromptRepository,
};

fn pull_link(raw: &str) -> Option<(String, Option<LinkedPrompt>)> {
    let (pull, prompt) = match parse_prompt_link(raw).ok()? {
        Some(link) => {
            let PromptDestination::PullRequest(pull) = link.destination else {
                return None;
            };
            (pull, link.prompt)
        }
        None => (PromptPullRequest::parse(raw)?, None),
    };
    Some((
        format!("{}#{}", pull.repository.slug(), pull.number),
        prompt,
    ))
}

#[derive(Clone)]
pub enum Edit {
    Choose,
    Query(String),
    Select(Option<u64>),
    Clone,
    Pull,
    PullLink(String),
    UsePull,
    Repository(String),
    Use,
    Back,
    Text(String),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ProjectAccess {
    #[default]
    Unknown,
    Unrestricted,
    ExistingOnly,
}

#[derive(Default)]
pub(in crate::companion) struct Draft {
    pub model: Option<ModelChoice>,
    pub project: Option<Uuid>,
    projects: Vec<MobileProject>,
    pub(super) access: ProjectAccess,
    pub preferred: Option<String>,
    pub(super) choosing: bool,
    cloning: bool,
    repository: String,
    source: Option<String>,
    pull_link: Option<String>,
    pull: Option<String>,
    hidden_removed: bool,
    pub text: String,
    ready: bool,
    pub error: Option<&'static str>,
    query: String,
}

fn command(key: Key, title: &str, edit: Edit) -> View<Action> {
    action(key, title, Event::Create(edit))
}

impl Draft {
    pub(super) fn reset(&mut self) {
        *self = Self {
            access: self.access,
            ..Self::default()
        };
    }

    pub fn projects(&mut self, projects: Vec<MobileProject>) {
        self.access = if projects.iter().any(|p| p.existing_only) {
            ProjectAccess::ExistingOnly
        } else {
            ProjectAccess::Unrestricted
        };
        let preferred = self.preferred.as_ref().and_then(|name| {
            let mut matches = projects.iter().filter(|p| &p.name == name);
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        });
        self.project = preferred
            .or_else(|| projects.iter().find(|p| p.current))
            .map(|p| p.id);
        self.projects = projects;
        self.ready = true;
    }

    fn selected(&self) -> Option<&MobileProject> {
        let id = self.project?;
        self.projects.iter().find(|p| p.id == id)
    }

    fn matching_projects(&self) -> impl Iterator<Item = (u64, &MobileProject)> {
        let query = self.query.trim().to_lowercase();
        (0u64..)
            .zip(&self.projects)
            .filter(move |(_, p)| p.name.to_lowercase().contains(&query))
    }

    pub(super) fn destination_ready(&self) -> bool {
        self.ready
            && !self.choosing
            && !self.cloning
            && (self.access == ProjectAccess::Unrestricted
                || (self.selected().is_some() && self.source.is_none() && self.pull.is_none()))
    }

    pub fn update(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if !self.ready && !matches!(edit, Edit::Text(_)) {
            return;
        }
        if self.access == ProjectAccess::ExistingOnly
            && !matches!(
                edit,
                Edit::Choose | Edit::Query(_) | Edit::Select(Some(_)) | Edit::Back | Edit::Text(_)
            )
        {
            return;
        }
        self.error = None;
        match edit {
            Edit::Choose => {
                self.query.clear();
                self.choosing = true;
            }
            Edit::Query(value) => self.query = value,
            Edit::Select(key) => {
                if !self.choosing {
                    return;
                }
                let project = if let Some(key) = key {
                    let Some((_, row)) = self.matching_projects().find(|(i, _)| *i == key) else {
                        return;
                    };
                    Some(row.id)
                } else {
                    None
                };
                if self.access == ProjectAccess::ExistingOnly && project != self.project {
                    self.model = None;
                }
                self.project = project;
                self.source = None;
                self.pull = None;
                self.choosing = false;
            }
            Edit::Pull => {
                self.pull_link = Some(String::new());
                cx.focus("pull-link");
            }
            Edit::PullLink(value) => self.pull_link = Some(value),
            Edit::UsePull => {
                let Some((pull, prompt)) = self.pull_link.as_deref().and_then(pull_link) else {
                    return;
                };
                if let Some(prompt) = prompt {
                    if !self.text.is_empty() {
                        self.text.push('\n');
                    }
                    self.text.push_str(&prompt.text);
                    self.hidden_removed |= prompt.removed_hidden_characters;
                }
                self.pull = Some(pull);
                self.source = None;
                self.project = None;
                self.pull_link = None;
                self.choosing = false;
            }
            Edit::Clone => {
                self.cloning = true;
                self.repository.clear();
                cx.focus("repository");
            }
            Edit::Repository(value) => self.repository = value,
            Edit::Use => {
                if PromptRepository::parse(&self.repository).is_some() {
                    self.project = None;
                    self.pull = None;
                    self.source = Some(self.repository.clone());
                    self.cloning = false;
                    self.choosing = false;
                }
            }
            Edit::Back if self.pull_link.is_some() => self.pull_link = None,
            Edit::Back if self.cloning => self.cloning = false,
            Edit::Back => self.choosing = false,
            Edit::Text(value) => self.text = value,
        }
    }

    pub fn target(&self) -> Option<MobileLinkTarget> {
        if !self.destination_ready() {
            return None;
        }
        if let Some(pull) = &self.pull {
            return Some(MobileLinkTarget {
                project_id: None,
                repository: None,
                provider: None,
                model: None,
                pull_request: Some(pull.clone()),
            });
        }
        let target = MobileLinkTarget {
            project_id: self.project,
            repository: match &self.source {
                Some(url) => Some(PromptRepository::parse(url)?.slug()),
                None => None,
            },
            provider: self.model.as_ref().map(|m| m.provider.as_str().to_owned()),
            model: self
                .model
                .as_ref()
                .map(|m| m.id.clone())
                .filter(|s| !s.is_empty()),
            pull_request: None,
        };
        target.destination().ok()?;
        Some(target)
    }

    pub fn view(
        &self,
        views: &mut Vec<View<Action>>,
        writable: bool,
        unavailable: bool,
        host: Option<&str>,
    ) {
        if let Some(link) = &self.pull_link {
            views.push(command("cancel-pull", "Back", Edit::Back));
            views.push(
                input(
                    "pull-link",
                    "GitHub pull request or Bruhs link",
                    link,
                    |v| Action::Page(Event::Create(Edit::PullLink(v))),
                )
                .height(44),
            );
            let parsed = pull_link(link);
            if !link.trim().is_empty() && parsed.is_none() {
                views.push(
                    label(
                        "invalid-pull",
                        "Enter a pull request link or owner/repository#number.",
                    )
                    .height(58),
                );
            }
            let append = parsed.as_ref().is_some_and(|(_, prompt)| prompt.is_some())
                && !self.text.is_empty();
            views.push(
                command(
                    "use-pull",
                    if append {
                        "Use pull request and append to draft"
                    } else {
                        "Use pull request"
                    },
                    Edit::UsePull,
                )
                .enabled(parsed.is_some()),
            );
            views.push(spacer());
        } else if self.cloning {
            views.push(command("cancel-clone", "Cancel clone", Edit::Back));
            views.push(
                input("repository", "GitHub repository", &self.repository, |v| {
                    Action::Page(Event::Create(Edit::Repository(v)))
                })
                .height(44),
            );
            let valid = PromptRepository::parse(&self.repository).is_some();
            if !self.repository.trim().is_empty() && !valid {
                views.push(label("invalid", "Enter a GitHub URL or owner/repository.").height(48));
            }
            views.push(command("use", "Use repository", Edit::Use).enabled(valid));
            views.push(spacer());
        } else if self.choosing {
            views.push(command("back", "Back", Edit::Back));
            views.push(
                input("project-query", "Search projects", &self.query, |v| {
                    Action::Page(Event::Create(Edit::Query(v)))
                })
                .height(44),
            );
            if self.access == ProjectAccess::Unrestricted {
                views.push(command("clone", "Clone repository…", Edit::Clone));
                views.push(command("pull-request", "Open pull request…", Edit::Pull));
                views.push(command("no-project", "No project", Edit::Select(None)));
            }
            let rows = Rows::new(
                self.matching_projects()
                    .map(|(id, p)| Item::new(id, p.name.as_str())),
            )
            .expect("project indices");
            views.push(list_box("sources", "Projects", rows, |key| {
                Action::Page(Event::Create(Edit::Select(Some(key))))
            }));
        } else {
            views.push(action("back", "Back", Event::Switch(Tab::Threads)));
            let name = self
                .pull
                .as_deref()
                .or(self.source.as_deref())
                .or_else(|| self.selected().map(|p| p.name.as_str()))
                .or((self.ready && self.access == ProjectAccess::Unrestricted)
                    .then_some("No project"));
            if let Some(name) = name {
                views.push(command(
                    "change-project",
                    &format!("Change project, {name}"),
                    Edit::Choose,
                ));
            }
            views.push(
                command("choose-project", "Choose a project", Edit::Choose).enabled(self.ready),
            );
            if self.hidden_removed {
                views.push(label("hidden-removed", "Hidden characters were removed.").height(44));
            }
            if self.pull.is_some() {
                if let Some(host) = host {
                    views.push(label("pull-computer", format!("Prepare on {host}")).height(44));
                }
            } else {
                let model = self
                    .model
                    .as_ref()
                    .map_or("Computer default", |m| m.label.as_str());
                views.push(
                    action("model", format!("Choose model, {model}"), Event::LoadModels)
                        .enabled(self.destination_ready()),
                );
            }
            if let Some(error) = self.error {
                views.push(label("draft-error", error).height(58));
            }
            if writable {
                views.push(
                    action(
                        "creation-tools",
                        "Add to thread",
                        Event::Picker(Some(Picker::Tools)),
                    )
                    .enabled(!unavailable),
                );
                let (key, title) = if self.pull.is_some() {
                    ("prepare-pull", "Prepare on computer")
                } else {
                    ("create-send", "Send")
                };
                views.push(
                    button(
                        key,
                        title,
                        Action::Creation(super::super::creation::Event::Start),
                    )
                    .height(44)
                    .enabled(
                        !unavailable
                            && self.destination_ready()
                            && (self.pull.is_some() || !self.text.trim().is_empty()),
                    ),
                );
            } else {
                views.push(
                    label(
                        "draft-info",
                        "Read-only preview. Drafts stay on this screen.",
                    )
                    .height(44),
                );
            }
            views.push(editor("draft", "Ask anything", 1, &self.text, |v| {
                Action::Page(Event::Create(Edit::Text(v)))
            }));
        }
    }
}
