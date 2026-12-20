use crate::{Action, Sidebar};
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    mobile::{MobileAction, MobileDevice, MobileRead, MobileReadReply, MobileScope, MobileScopes},
    Uuid,
};
use peel::Context;
use std::{
    cell::RefCell,
    future::poll_fn,
    rc::Rc,
    task::{self, Poll},
};

mod projection;
mod projects;
pub use projects::{Projects, ScratchJob, ScratchResult};

/// A new pairing's inactivity window. Existing devices keep their own grants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lifetime {
    Hour,
    Day,
    Week,
    #[default]
    Month,
}

impl Lifetime {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hour => "1 hour",
            Self::Day => "1 day",
            Self::Week => "7 days",
            Self::Month => "30 days",
        }
    }

    pub fn duration(self) -> std::time::Duration {
        let hours = match self {
            Self::Hour => 1,
            Self::Day => 24,
            Self::Week => 7 * 24,
            Self::Month => 30 * 24,
        };
        std::time::Duration::from_secs(hours * 3600)
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    SetLifetime(Lifetime),
    Start,
    StartRemote,
    Switch { remote: bool },
    Stop,
    Pair,
    PairPrompts,
    PairProjects,
    PairApprovals,
    PairReviews,
    PairDiff,
    PairTerminal { input: bool },
    Copy,
    Cancel,
    Revoke(Uuid),
    Scratch { device: Uuid, enabled: bool },
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dispatch {
    Applied,
    Queued,
}

pub type Outcome = Result<Dispatch, &'static str>;

#[derive(Default)]
pub struct Status {
    pub lifetime: Lifetime,
    pub remote: bool,
    pub offering_prompts: bool,
    pub offering_projects: bool,
    pub offering_approvals: bool,
    pub offering_diff: bool,
    pub offering_terminal: Option<bool>,
    pub available: bool,
    pub busy: bool,
    pub running: bool,
    pub offering: bool,
    pub devices: Vec<MobileDevice>,
    pub scratch: Option<Vec<Uuid>>,
    pub notice: Option<&'static str>,
}

pub struct Workspace<'a> {
    sidebar: &'a mut Sidebar,
    cx: &'a mut Context<Action>,
    projects: Option<&'a Projects>,
}

#[derive(PartialEq, Eq)]
pub enum ModelSource {
    Thread(String),
    Scratch(Uuid),
}

pub struct Choices {
    source: ModelSource,
    path: String,
    catalog: WriterCatalog,
}

impl Workspace<'_> {
    pub fn for_device<'a>(&'a mut self, projects: Option<&'a Projects>) -> Workspace<'a> {
        Workspace {
            sidebar: self.sidebar,
            cx: self.cx,
            projects,
        }
    }

    pub fn supports_scratch(&self) -> bool {
        self.sidebar.supports_scratch()
    }

    pub fn read(&self, read: &MobileRead, scopes: &MobileScopes) -> Option<MobileReadReply> {
        if !scopes.contains(&MobileScope::Read) || !scopes.contains(&read.scope()) {
            return None;
        }
        match read {
            MobileRead::Terminal | MobileRead::Console => {
                if !scopes.contains(&MobileScope::Terminal) {
                    return None;
                }
                let screen = self.sidebar.terminal.phone_console();
                Some(if matches!(read, MobileRead::Console) {
                    MobileReadReply::Console(screen)
                } else {
                    MobileReadReply::Terminal(screen.map(|c| c.text))
                })
            }
            _ => self.sidebar.phone_read_for(read, scopes, self.projects),
        }
    }

    fn project(&self, id: &str) -> Option<&str> {
        let thread = self.sidebar.threads.get(id)?;
        (self.sidebar.phone_visible_for(id, self.projects)
            && self.sidebar.live.as_ref()?.phone_ready(thread))
        .then(|| thread.reply.project_path())
    }

    pub fn visible_project(&self, thread: &str) -> Option<&str> {
        self.sidebar
            .phone_visible(thread)
            .then(|| self.sidebar.threads[thread].reply.project_path())
    }

    pub fn current_model_source(&self) -> Option<ModelSource> {
        let current = &self.sidebar.current;
        self.project(current)
            .map(|_| ModelSource::Thread(current.clone()))
    }

    fn model_path(&self, source: &ModelSource) -> Option<&str> {
        match source {
            ModelSource::Thread(id) => self.project(id),
            ModelSource::Scratch(id)
                if self.supports_scratch() && self.projects?.scratch_offer() == Some(*id) =>
            {
                self.sidebar.live.as_ref()?.general_home.as_deref()
            }
            _ => None,
        }
    }

    pub fn load_models(
        &self,
        source: ModelSource,
    ) -> Option<impl FnOnce() -> std::io::Result<Choices> + Send + 'static> {
        let path = self.model_path(&source)?.to_owned();
        let load = self.sidebar.models.load.clone()?;
        let runtimes = self.sidebar.models.runtimes.clone();
        Some(move || {
            let mut catalog = load(std::path::Path::new(&path))?;
            if let Some(host) = runtimes {
                crate::model_picker::extend_catalog(
                    &*host,
                    std::path::Path::new(&path),
                    &mut catalog,
                )?;
            }
            Ok(Choices {
                source,
                path,
                catalog,
            })
        })
    }

    pub fn models(&self, choices: &Choices) -> Option<MobileReadReply> {
        if self.model_path(&choices.source)? != choices.path {
            return None;
        }
        Some(MobileReadReply::Models(
            self.sidebar.phone_catalog(&choices.catalog),
        ))
    }

    pub fn apply(
        &mut self,
        action: &MobileAction,
        choices: Option<&Choices>,
        scopes: &MobileScopes,
    ) -> Outcome {
        if !scopes.contains(&MobileScope::Read) || !scopes.contains(&action.scope()) {
            return Err("Check phone access on the computer.");
        }
        let dispatch = match action {
            MobileAction::TerminalInput { session, input }
                if scopes.contains(&MobileScope::Terminal) =>
            {
                self.sidebar
                    .terminal
                    .phone_input(*session, input)
                    .map_err(|_| "Check the active terminal before sending input.")?;
                return Ok(Dispatch::Queued);
            }
            MobileAction::Prompt { thread_id, text } => {
                self.sidebar
                    .phone_prompt_for(thread_id, text, self.cx, self.projects)
            }
            MobileAction::SetModel {
                thread_id,
                expected_model,
                model,
            } => {
                let choices = choices
                    .filter(|c| {
                        matches!(&c.source, ModelSource::Thread(id) if id == thread_id)
                            && self.project(thread_id) == Some(c.path.as_str())
                    })
                    .ok_or("Reload the model list on your phone.")?;
                self.sidebar.phone_set_model_for(
                    thread_id,
                    expected_model,
                    model,
                    &choices.catalog,
                    self.projects,
                )
            }
            MobileAction::Permission { .. } | MobileAction::AnswerQuestion { .. } => {
                self.sidebar.phone_decide(action, scopes, self.cx)
            }
            _ => Err("Complete this action on the computer."),
        }?;
        self.sidebar.schedule_checkpoint(self.cx, false);
        Ok(dispatch)
    }
}

/// The host owns the listener, credential checks and command receipts.
/// Only access a workspace inside the matching lease or command commit.
pub trait Host {
    fn control(&mut self, command: Command, workspace: &mut Workspace<'_>) -> Status;
    fn poll_ready(&mut self, cx: &mut task::Context<'_>) -> Poll<()>;
    fn link(&self) -> Option<&str>;
    fn changed(&mut self);
    fn terminal_changed(&mut self) {}
}

pub(crate) type Service = Rc<RefCell<Box<dyn Host>>>;
pub(crate) type Factory = Box<dyn FnOnce(std::path::PathBuf) -> Box<dyn Host>>;

const LISTEN: &str = "phone-host";

impl Sidebar {
    pub(crate) fn phone_terminal_changed(&self) {
        if self.dock.phone.running {
            if let Some(service) = &self.dock.host {
                service.borrow_mut().terminal_changed();
            }
        }
    }

    pub(crate) fn control_phone(&mut self, command: Command, cx: &mut Context<Action>) {
        let Some(service) = self.dock.host.clone() else {
            return;
        };
        if !matches!(command, Command::Refresh | Command::Cancel) && !self.sharing_open() {
            return;
        }
        if matches!(command, Command::Copy) {
            self.dock.phone.notice = Some(
                if service
                    .borrow()
                    .link()
                    .is_some_and(|link| cx.copy_text(link))
                {
                    "Pairing link copied. Share it only with your phone."
                } else {
                    "Couldn’t copy the link. Check that pairing is still open."
                },
            );
            return;
        }
        let was_offering = self.dock.phone.offering;
        self.dock.phone = service.borrow_mut().control(
            command,
            &mut Workspace {
                sidebar: self,
                cx,
                projects: None,
            },
        );
        if self.dock.phone.offering && !was_offering {
            self.set_pairing_qr(service.borrow().link());
        } else if was_offering && !self.dock.phone.offering {
            self.set_pairing_qr(None);
        }
        if self.dock.phone.busy || self.dock.phone.running {
            cx.local(
                LISTEN,
                poll_fn(move |waker| {
                    service
                        .borrow_mut()
                        .poll_ready(waker)
                        .map(|()| Action::Phone(Command::Refresh))
                }),
            );
        } else {
            cx.cancel(LISTEN);
        }
    }
}
