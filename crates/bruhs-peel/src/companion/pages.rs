//! Optional reads and local preferences. Page requests share a cancellation
//! key so leaving the page invalidates any outstanding worker result.
use super::{
    creation, media,
    paired::{self, Failure},
    Action,
};
use bruhs_models::{mobile::*, runtime_models::ModelChoice, Uuid};
use create::ProjectAccess;
use peel::*;
use std::sync::Arc;

mod create;
mod preferences;
pub mod terminal;
#[cfg(test)]
mod tests;
mod usage;

#[derive(Clone)]
pub struct Connection {
    pub host: String,
    pub terminal: Option<terminal::Watch>,
    pub device: MobileDevice,
    pub answer_files: Option<super::question::files::Files>,
    pub open_web: Option<OpenWeb>,
    pub device_inputs: Option<super::media::Device>,
    pub read: Arc<dyn Fn(Request) -> Result<Data, Failure> + Send + Sync>,
    pub model: Option<ModelChoice>,
    pub save_model: Option<SaveModel>,
    pub save_pin: Option<SavePin>,
    pub appearance: Option<bool>,
    pub save_appearance: Option<SaveAppearance>,
    pub drafts: Option<Drafts>,
    pub saved: Option<super::prompts::Saved>,
    pub submit: Option<super::commands::Submit>,
}
#[derive(Clone)]
pub struct Drafts {
    pub values: std::collections::BTreeMap<String, String>,
    pub save: SaveDraft,
}
pub type OpenWeb = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type SavePin = Arc<dyn Fn(&str, bool) -> Result<(), Failure> + Send + Sync>;
pub type SaveDraft = Arc<dyn Fn(&str, &str) -> Result<(), Failure> + Send + Sync>;
pub type SaveAppearance = fn(Option<bool>) -> Result<(), Failure>;
pub type SaveModel = Arc<dyn Fn(Option<ModelChoice>) -> Result<(), Failure> + Send + Sync>;

impl Connection {
    pub(super) fn can_read_at(&self, now: i64) -> bool {
        !self.device.revoked
            && self.device.expires_at_ms > now
            && self.device.scopes.contains(&MobileScope::Read)
    }
}

#[derive(Clone, Default)]
pub enum TextSource {
    #[default]
    Diff,
    QuestionLink {
        link: String,
        review: Arc<MobileQuestion>,
    },
    Message {
        index: usize,
        reference: String,
    },
}

impl TextSource {
    pub fn scope(&self) -> MobileScope {
        match self {
            Self::Diff | Self::QuestionLink { .. } => MobileScope::Diff,
            Self::Message { .. } => MobileScope::Read,
        }
    }
}

pub enum Request {
    CheckConnection,
    CheckPreview,
    CheckCreation,
    Text {
        source: TextSource,
        thread: String,
        offset: usize,
        revision: Option<String>,
    },
    Limits(Option<String>),
    History(MobileUsageQuery),
    Projects,
    Models(Option<Uuid>),
    ThreadModels(String),
    Link(Uuid),
}

impl Request {
    pub fn scope(&self) -> MobileScope {
        match self {
            Self::CheckConnection => MobileScope::Read,
            Self::CheckPreview => MobileScope::Diff,
            Self::ThreadModels(_) => MobileScope::Prompt,
            Self::Text { source, .. } => source.scope(),
            Self::Limits(_) | Self::History(_) => MobileScope::Usage,
            Self::CheckCreation | Self::Projects | Self::Models(_) | Self::Link(_) => {
                MobileScope::LinkedDrafts
            }
        }
    }
}

#[derive(Clone)]
pub enum Data {
    Connected,
    PreviewAllowed,
    CreationAllowed,
    Text(MobileTextPage),
    Limits(MobileLimits),
    History(Box<MobileUsageHistory>),
    Projects(Vec<MobileProject>),
    Models(Vec<ModelChoice>),
    Linked(MobileLinkedDraft),
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Threads,
    Usage,
    Settings,
    Create,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Computer,
    Tools,
}

#[derive(Clone)]
pub enum Event {
    Picker(Option<Picker>),
    Switch(Tab),
    Sharing,
    LoadModels,
    Model(u64),
    CloseModels,
    Loaded(Option<Arc<Data>>),
    Usage(usage::Edit),
    Create(create::Edit),
    Appearance(Option<bool>),
}

#[derive(Default)]
pub(super) struct Pages {
    pub tab: Tab,
    pub connection: Option<Connection>,
    pub(super) computer_selector: ButtonBinding,
    pub origin: Option<String>,
    pub appearance: Option<bool>,
    pub(super) sharing: bool,
    pub(super) management: Option<Box<paired::ManagementPage>>,
    models: Option<Vec<ModelChoice>>,
    resume_draft: bool,
    picker: Option<Picker>,
    loading: bool,
    failed: bool,
    usage: usage::Report,
    pub(super) draft: create::Draft,
}

fn action(key: Key, title: impl Into<peel::Caption>, event: Event) -> View<Action> {
    button(key, title, Action::Page(event)).height(44)
}

impl Pages {
    pub(super) fn close_review(&mut self) {
        if let Some(page) = &mut self.management {
            page.close_review();
        }
    }

    pub(super) fn creating(&self) -> bool {
        self.tab == Tab::Create && self.models.is_none() && !self.draft.choosing
    }

    pub(super) fn close_picker(&mut self) {
        self.picker = None;
        self.resume_draft = false;
    }

    pub(super) fn tools_open(&self) -> bool {
        self.picker == Some(Picker::Tools)
    }

    pub(super) fn form_ready(&self) -> bool {
        self.creating()
            && self.picker.is_none()
            && !self.loading
            && !self.failed
            && self.draft.destination_ready()
    }

    pub(super) fn can_create_empty(&self) -> bool {
        self.tools_open()
            && self.creating()
            && self.can_send_first()
            && self.allowed(MobileScope::Read)
            && !self.loading
            && !self.failed
            && self.draft.destination_ready()
            && self
                .draft
                .target()
                .is_some_and(|target| target.pull_request.is_none())
            && self.draft.text.trim().is_empty()
    }

    pub(super) fn can_send_first(&self) -> bool {
        self.tab == Tab::Create
            && self.allowed(MobileScope::Prompt)
            && self.allowed(MobileScope::LinkedDrafts)
            && self
                .connection
                .as_ref()
                .is_some_and(|c| c.submit.is_some() && c.drafts.is_some())
    }
    pub fn can_create(&self) -> bool {
        self.allowed(MobileScope::LinkedDrafts)
    }
    pub(super) fn allowed(&self, scope: MobileScope) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|c| c.device.scopes.contains(&scope))
    }

    pub(super) fn resume_creation(&mut self, cx: &mut Context<Action>) {
        if self.tab == Tab::Create && self.loading {
            let request = if self.draft.destination_ready() {
                Request::Models(self.draft.project)
            } else {
                Request::Projects
            };
            self.load(request, cx);
        }
    }

    fn load(&mut self, request: Request, cx: &mut Context<Action>) {
        if !self.allowed(request.scope()) {
            return;
        }
        let Some(c) = &self.connection else {
            return;
        };
        self.failed = false;
        self.loading = true;
        let read = c.read.clone();
        cx.latest("page", move || match read(request) {
            Ok(data) => Action::Page(Event::Loaded(Some(Arc::new(data)))),
            Err(Failure::Unavailable) => Action::Page(Event::Loaded(None)),
            Err(reason) => Action::Connection(super::paired::Event::Failed(reason)),
        });
    }

    pub fn update(
        &mut self,
        event: Event,
        project: Option<&str>,
        cx: &mut Context<Action>,
    ) -> bool {
        match event {
            Event::Picker(choice) => {
                if !self.creating()
                    || self.loading
                    || (choice == Some(Picker::Tools) && !self.can_send_first())
                {
                    return false;
                }
                if self.picker.is_none() && choice.is_some() {
                    self.resume_draft = cfg!(target_os = "ios") && cx.focused() == Some("draft");
                } else if choice.is_none() && std::mem::take(&mut self.resume_draft) {
                    cx.focus("draft");
                }
                self.picker = choice;
            }
            Event::Switch(tab) => {
                cx.cancel("page");
                self.close_review();
                self.sharing = false;
                self.close_picker();
                self.models = None;
                self.failed = false;
                self.loading = false;
                self.tab = tab;
                self.usage = usage::Report::default();
                self.draft.reset();
                match tab {
                    Tab::Usage => self.load(self.usage.request(), cx),
                    Tab::Create => {
                        self.draft.preferred = project.map(str::to_owned);
                        self.load(Request::Projects, cx);
                    }
                    _ => {}
                }
                return true;
            }
            Event::Sharing => {
                cx.cancel("page");
                self.loading = false;
                self.close_review();
                self.sharing = !self.sharing;
            }
            Event::Appearance(value) => {
                self.failed = self
                    .connection
                    .as_ref()
                    .and_then(|c| c.save_appearance)
                    .is_some_and(|save| save(value).is_err());
                if !self.failed {
                    self.appearance = value;
                }
            }
            Event::Usage(edit) => {
                if self.tab != Tab::Usage
                    || !self.allowed(MobileScope::Usage)
                    || (self.loading && matches!(edit, usage::Edit::Refresh))
                {
                    return false;
                }
                if self.usage.update(edit) {
                    self.load(self.usage.request(), cx);
                }
            }
            Event::Create(edit) => {
                if self.tab != Tab::Create || self.models.is_some() {
                    return false;
                }
                if matches!(edit, create::Edit::Choose)
                    && self.draft.access == ProjectAccess::ExistingOnly
                    && self.draft.destination_ready()
                {
                    cx.cancel("page");
                    self.loading = false;
                    self.failed = false;
                }
                if matches!(edit, create::Edit::Choose) {
                    self.resume_draft = cfg!(target_os = "ios") && cx.focused() == Some("draft");
                }
                self.draft.update(edit, cx);
                if !self.draft.choosing && std::mem::take(&mut self.resume_draft) {
                    cx.focus("draft");
                }
            }
            Event::Loaded(data) => {
                self.loading = false;
                self.failed = data.is_none();
                if let Some(data) = data {
                    match Arc::unwrap_or_clone(data) {
                        Data::Projects(rows) => {
                            self.draft.projects(rows);
                            match (self.tab, self.draft.access) {
                                (Tab::Settings, ProjectAccess::Unrestricted) => {
                                    self.load(Request::Models(None), cx)
                                }
                                (Tab::Create, ProjectAccess::Unrestricted) => {
                                    self.draft.model =
                                        self.connection.as_ref().and_then(|c| c.model.clone());
                                }
                                _ => {}
                            }
                        }
                        Data::Models(rows) => {
                            self.resume_draft = cfg!(target_os = "ios")
                                && self.tab == Tab::Create
                                && cx.focused() == Some("draft");
                            self.models = Some(rows);
                        }
                        data => self.usage.receive(data),
                    }
                }
            }
            Event::LoadModels => match self.tab {
                Tab::Create if self.draft.destination_ready() => {
                    self.load(Request::Models(self.draft.project), cx);
                }
                Tab::Settings => match self.draft.access {
                    ProjectAccess::Unknown => self.load(Request::Projects, cx),
                    ProjectAccess::Unrestricted => self.load(Request::Models(None), cx),
                    ProjectAccess::ExistingOnly => {}
                },
                _ => {}
            },
            Event::CloseModels => self.close_models(cx),
            Event::Model(id) => {
                let Some(models) = &self.models else {
                    return false;
                };
                let choice = if id == 0 {
                    None
                } else {
                    let Some(model) = usize::try_from(id - 1).ok().and_then(|i| models.get(i))
                    else {
                        return false;
                    };
                    Some(model.clone())
                };
                if self.tab == Tab::Create {
                    self.draft.model = choice;
                } else if let Some(c) = &mut self.connection {
                    let Some(save) = &c.save_model else {
                        return false;
                    };
                    if save(choice.clone()).is_err() {
                        self.failed = true;
                        return false;
                    }
                    c.model = choice;
                    self.failed = false;
                }
                self.close_models(cx);
            }
        }
        false
    }

    fn close_models(&mut self, cx: &mut Context<Action>) {
        self.models = None;
        if std::mem::take(&mut self.resume_draft) {
            cx.focus("draft");
        }
    }

    pub(super) fn creation_picker(&self) -> Option<View<Action>> {
        let picker = self.picker?;
        let mut views = vec![action("close-creation-tools", "Back", Event::Picker(None))];
        match picker {
            Picker::Tools => {
                if self.can_send_first()
                    && self
                        .connection
                        .as_ref()
                        .is_some_and(|c| c.device_inputs.is_some())
                {
                    views.push(
                        button(
                            "creation-file",
                            "Add text file",
                            Action::Media(media::Edit::Document),
                        )
                        .height(44),
                    );
                }
                views.push(
                    button(
                        "create-empty",
                        "Create empty thread",
                        Action::Creation(creation::Event::Empty),
                    )
                    .height(44)
                    .enabled(self.can_create_empty()),
                );
            }
            Picker::Computer => {
                if let Some(host) = &self.connection {
                    views.push(heading("current-host", host.host.as_str()).height(44));
                }
                if !self.draft.text.is_empty() {
                    views.push(
                        label(
                            "discard-notice",
                            "Switching computers discards this unsent message.",
                        )
                        .height(68),
                    );
                }
                views.push(
                    button(
                        "switch-host",
                        "Switch computer",
                        Action::Connection(paired::Event::List),
                    )
                    .height(44),
                );
            }
        }
        views.push(spacer());
        Some(
            row([
                spacer(),
                column(views).gap(8).padding(16).width(600),
                spacer(),
            ])
            .gap(0),
        )
    }

    pub fn view(&self, can_disconnect: bool, recording: bool) -> View<Action> {
        let mut children = vec![];
        if self.failed {
            children
                .push(label("page-error", "Couldn’t complete the request. Try again.").height(44));
        }
        if self.loading {
            children.push(label("page-loading", "Loading…").height(32));
        }
        if let Some(models) = &self.models {
            let items = std::iter::once(Item::new(0, "Use Computer default")).chain(
                (1u64..).zip(models).map(|(id, m)| {
                    Item::new(id, format!("Use {}, {}", m.label, m.provider.label()))
                }),
            );
            children.push(action("close-models", "Back", Event::CloseModels));
            children.push(list_box(
                "models",
                "Models",
                Rows::new(items).expect("unique choices"),
                |id| Action::Page(Event::Model(id)),
            ));
        } else {
            match self.tab {
                Tab::Settings => self.settings(&mut children, can_disconnect),
                Tab::Usage if self.allowed(MobileScope::Usage) => {
                    self.usage.view(&mut children, self.loading)
                }
                Tab::Usage => children.push(label(
                    "usage-access",
                    "Usage isn’t shared by this computer.",
                )),
                Tab::Create => self.draft.view(
                    &mut children,
                    self.can_send_first(),
                    self.loading || self.failed || recording,
                    self.connection.as_ref().map(|c| c.host.as_str()),
                ),
                Tab::Threads => {}
            }
        }
        column(children).gap(6)
    }

    pub(super) fn access_rows(&self, views: &mut Vec<View<Action>>) {
        if let Some(c) = &self.connection {
            views.push(heading("device", &c.device.name).height(40));
            views.push(label("computer", &c.host).height(32));
            for (key, title, scope) in [
                ("read", "Read threads", MobileScope::Read),
                ("prompt", "Send prompts", MobileScope::Prompt),
                ("approve", "Approve requests", MobileScope::Approve),
                ("diff", "View diffs", MobileScope::Diff),
                ("create", "New threads", MobileScope::LinkedDrafts),
                ("limits", "Usage", MobileScope::Usage),
                ("terminal", "View terminal", MobileScope::Terminal),
                (
                    "terminal-input",
                    "Terminal input",
                    MobileScope::TerminalInput,
                ),
            ] {
                let state = if self.allowed(scope) {
                    "allowed"
                } else {
                    "not allowed"
                };
                views.push(
                    label(key, format!("{title}, {state}"))
                        .accessibility(format!("{}, {state}", bruhs_ui::phone::permission(scope)))
                        .height(36),
                );
            }
        }
    }

    fn settings(&self, views: &mut Vec<View<Action>>, can_disconnect: bool) {
        if self.sharing {
            views.push(action("back", "Back", Event::Sharing));
            self.access_rows(views);
            return;
        }
        views.push(heading("settings-title", "Settings").height(44));
        views.push(heading("appearance", "Appearance").height(36));
        views.push(
            row([
                ("system", "System", None),
                ("light", "Light", Some(false)),
                ("dark", "Dark", Some(true)),
            ]
            .map(|(key, title, mode)| {
                action(key, title, Event::Appearance(mode))
                    .toggled(self.appearance == mode)
                    .enabled(self.appearance != mode)
            }))
            .height(44),
        );
        if let Some(c) = &self.connection {
            if self.can_create() && c.save_model.is_some() {
                if self.draft.access == ProjectAccess::ExistingOnly {
                    views.push(
                        label(
                            "project-model",
                            "Choose a model in New thread after selecting a project.",
                        )
                        .height(58),
                    );
                } else {
                    let model = c
                        .model
                        .as_ref()
                        .map_or("Computer default", |m| m.label.as_str());
                    views.push(
                        action(
                            "default-model",
                            format!("Default model, {model}"),
                            Event::LoadModels,
                        )
                        .enabled(!self.loading),
                    );
                }
            }
            views.push(action("sharing", "Sharing & access", Event::Sharing));
            views.push(
                button(
                    "disconnect",
                    "Disconnect",
                    Action::Connection(super::paired::Event::Disconnect),
                )
                .enabled(can_disconnect)
                .height(44),
            );
        }
        views.push(spacer());
    }
}
