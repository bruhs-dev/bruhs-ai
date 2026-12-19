use super::{Action, Sidebar};
use bruhs_models::{
    agent::AgentProvider,
    logic::cli_login::{
        CliSetup, CliSetupStep, SetupNote, INSTALL_WATCH_CHECKS, INSTALL_WATCH_INTERVAL_MS,
    },
};
use peel::Context;
use std::{collections::HashMap, future::Future, path::PathBuf, pin::Pin, sync::Arc};

mod banner;
mod host;
pub use host::SetupHost;

const CHECK: peel::Key = "account-setup";
const COPY: peel::Key = "setup-copy";
const TERMINAL: peel::Key = "setup-terminal-command";
const WATCH: peel::Key = "setup-install-watch";
pub(super) const AGENTS_KEY: peel::Key = "setup-ready-agents";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Initial,
    Recheck,
    Login,
    InstallGuide,
    /// A check while Install's terminal runs, until the CLI shows up.
    Watch,
}

/// Only the setup step crosses into the view. Keep account identities and
/// CLI output in the launcher.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ready,
    Disabled,
    GuideFailed,
    Needs(CliSetupStep),
}

/// A finished check. `command` is the exact terminal setup command the
/// runtime reported, shown instead of its generic login command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checked {
    pub status: Status,
    pub command: Option<String>,
    /// Why the check could not finish, shown under the title when the step
    /// is a failed check, an ACP agent to configure or a terminal setup.
    pub error: Option<String>,
}

impl From<Status> for Checked {
    fn from(status: Status) -> Self {
        Self {
            status,
            command: None,
            error: None,
        }
    }
}

/// The runtime and folder a check is for. ACP checks also read the agent
/// from the selected model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub provider: AgentProvider,
    pub model: String,
    pub project: PathBuf,
}

impl Target {
    fn of(thread: &crate::Thread) -> Self {
        Self {
            provider: AgentProvider::for_model(&thread.model.id),
            model: thread.model.id.clone(),
            project: thread.reply.settings_path().into(),
        }
    }

    fn key(&self) -> Key {
        let agent = (self.provider == AgentProvider::Acp)
            .then(|| {
                self.model
                    .strip_prefix("acp/")
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(id, _)| id.to_owned())
            })
            .flatten();
        Key {
            provider: self.provider,
            agent,
            project: self.project.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Key {
    provider: AgentProvider,
    agent: Option<String>,
    project: PathBuf,
}

#[derive(Clone)]
pub(crate) enum Event {
    Start(Operation),
    Finished(Checked),
    Copy,
    ClearCopy,
    OpenTerminal,
    Terminal {
        provider: AgentProvider,
        command: Option<String>,
    },
    Configure,
    Switch(String),
    Watch(u32),
    Agents(
        PathBuf,
        Vec<bruhs_models::logic::cli_login::SwitchAlternative>,
    ),
}

type Check = Pin<Box<dyn Future<Output = Checked>>>;
/// Account setup for every runtime and folder the window's threads use.
/// Each runtime and folder keeps its last result, so returning to one shows
/// it at once. One check runs at a time, for the current thread.
pub struct Account {
    check: Box<dyn Fn(Target, Operation) -> Check>,
    current: Option<Key>,
    known: HashMap<Key, Checked>,
    pending: Option<Operation>,
    unchanged: bool,
    copy_result: Option<bool>,
    pub(super) host: Option<Arc<dyn SetupHost>>,
    watching: Option<Key>,
    guide_failed: Option<Key>,
    agents: HashMap<PathBuf, Vec<bruhs_models::logic::cli_login::SwitchAlternative>>,
}

impl Account {
    /// The returned future belongs to the window. Dropping it must cancel
    /// any pending probe or interactive child process.
    pub fn new<F, O>(check: impl Fn(Target, Operation) -> F + 'static) -> Self
    where
        F: Future<Output = O> + 'static,
        O: Into<Checked>,
    {
        Self {
            check: Box::new(move |target, op| {
                let future = check(target, op);
                Box::pin(async move { future.await.into() })
            }),
            current: None,
            known: HashMap::new(),
            pending: None,
            unchanged: false,
            copy_result: None,
            host: None,
            watching: None,
            guide_failed: None,
            agents: HashMap::new(),
        }
    }

    fn status(&self, key: &Key) -> Option<Status> {
        self.known.get(key).map(|checked| checked.status)
    }

    fn pending_for(&self, key: &Key) -> Option<Operation> {
        self.pending.filter(|_| self.current.as_ref() == Some(key))
    }

    fn start(&mut self, target: Target, operation: Operation, cx: &mut Context<Action>) {
        let key = target.key();
        if self.current.as_ref() != Some(&key) {
            if self.pending.take().is_some() {
                cx.cancel(CHECK);
            }
            self.current = Some(key.clone());
            self.unchanged = false;
            self.copy_result = None;
            self.watching = None;
            self.guide_failed = None;
            cx.cancel(COPY);
            cx.cancel(WATCH);
        } else if self.pending.is_some() {
            if operation == Operation::Recheck && self.pending == Some(Operation::Watch) {
                self.pending = Some(Operation::Recheck);
                self.unchanged = false;
            }
            return;
        }
        let status = self.status(&key);
        let allowed = match operation {
            Operation::Initial => status.is_none(),
            Operation::Recheck => true,
            Operation::InstallGuide => matches!(
                status,
                Some(
                    Status::Needs(CliSetupStep::Install | CliSetupStep::InstallGuide)
                        | Status::GuideFailed
                )
            ),
            Operation::Watch => status == Some(Status::Needs(CliSetupStep::Install)),
            Operation::Login => matches!(
                status,
                Some(Status::Needs(
                    CliSetupStep::SignIn | CliSetupStep::SignInIncomplete
                ))
            ),
        };
        if !allowed {
            return;
        }
        self.pending = Some(operation);
        if operation == Operation::Recheck {
            self.agents.remove(&key.project);
        }
        if operation != Operation::Watch {
            self.unchanged = false;
        }
        if operation == Operation::InstallGuide {
            self.guide_failed = None;
        }
        self.copy_result = None;
        cx.cancel(COPY);
        let future = (self.check)(target, operation);
        cx.local(CHECK, async move {
            Action::Setup(Event::Finished(future.await))
        });
    }

    fn finish(&mut self, mut checked: Checked) {
        let (Some(operation), Some(key)) = (self.pending.take(), self.current.clone()) else {
            return;
        };
        if operation == Operation::InstallGuide {
            if checked.status == Status::GuideFailed {
                self.guide_failed = Some(key);
            }
            return;
        }
        let before = self.status(&key);
        if before == Some(Status::Needs(CliSetupStep::SignInIncomplete))
            && checked.status == Status::Needs(CliSetupStep::SignIn)
        {
            checked.status = Status::Needs(CliSetupStep::SignInIncomplete);
        }
        if operation != Operation::Watch {
            self.unchanged = operation == Operation::Recheck && before == Some(checked.status);
        }
        self.known.insert(key, checked);
    }

    fn find_agents(
        &self,
        runtimes: &crate::dock::settings::providers::Runtimes,
        thread: &crate::Thread,
        cx: &mut Context<Action>,
    ) {
        let (Some(host), Some(key)) = (self.host.clone(), self.current.as_ref()) else {
            return;
        };
        if matches!(self.status(key), None | Some(Status::Ready))
            || self.pending.is_some()
            || self.agents.contains_key(&key.project)
            || self.built_in_alternative(runtimes, thread).is_some()
        {
            return;
        }
        let project = key.project.clone();
        cx.latest(AGENTS_KEY, move || {
            let ready = host.ready_agents(&project);
            Action::Setup(Event::Agents(project, ready))
        });
    }

    pub(crate) fn forget(&mut self, provider: AgentProvider) {
        let current = self.current.clone();
        self.known
            .retain(|key, _| key.provider != provider || current.as_ref() == Some(key));
    }

    pub(super) fn ready_for(&self, thread: &crate::Thread) -> bool {
        let key = Target::of(thread).key();
        self.status(&key) == Some(Status::Ready) && self.pending_for(&key).is_none()
    }

    pub(super) fn can_send(&self, thread: &crate::Thread) -> bool {
        self.status(&Target::of(thread).key()) == Some(Status::Ready)
    }

    fn command(&self, key: &Key) -> Option<String> {
        let checked = self.known.get(key)?;
        let Status::Needs(step) = checked.status else {
            return None;
        };
        if step == CliSetupStep::TerminalSetup {
            return checked.command.clone();
        }
        step.command(CliSetup::for_provider(key.provider)?)
    }

    fn open_terminal(&mut self, target: Target, terminal: bool, cx: &mut Context<Action>) {
        let key = target.key();
        let (Some(host), true) = (self.host.clone(), terminal) else {
            return;
        };
        let Some(step @ (CliSetupStep::Install | CliSetupStep::TerminalSetup)) = self.step(&key)
        else {
            return;
        };
        let provider = key.provider;
        let sign_in = step == CliSetupStep::TerminalSetup;
        cx.latest(TERMINAL, move || {
            let command = host.terminal_command(provider, sign_in);
            Action::Setup(Event::Terminal { provider, command })
        });
        if !sign_in && self.watching.as_ref() != Some(&key) {
            self.watching = Some(key);
            cx.after(WATCH, WATCH_INTERVAL, Action::Setup(Event::Watch(1)));
        }
    }

    fn watch(&mut self, target: Target, count: u32, cx: &mut Context<Action>) {
        let key = target.key();
        if self.watching.as_ref() != Some(&key)
            || self.current.as_ref() != Some(&key)
            || self.status(&key) != Some(Status::Needs(CliSetupStep::Install))
        {
            self.watching = None;
            return;
        }
        if self.pending.is_none() {
            self.start(target, Operation::Watch, cx);
        }
        if count < INSTALL_WATCH_CHECKS {
            cx.after(
                WATCH,
                WATCH_INTERVAL,
                Action::Setup(Event::Watch(count + 1)),
            );
        } else {
            self.watching = None;
        }
    }

    fn step(&self, key: &Key) -> Option<CliSetupStep> {
        match self.status(key)? {
            Status::Needs(step) => Some(step),
            Status::GuideFailed => Some(CliSetupStep::InstallGuide),
            Status::Ready | Status::Disabled => None,
        }
    }

    fn disabled_in(&self, provider: AgentProvider, project: &std::path::Path) -> bool {
        self.known.iter().any(|(key, checked)| {
            key.provider == provider
                && key.project.as_path() == project
                && checked.status == Status::Disabled
        })
    }

    fn ready_elsewhere(&self, provider: AgentProvider, project: &std::path::Path) -> bool {
        self.known.iter().any(|(key, checked)| {
            key.provider == provider
                && key.agent.is_none()
                && key.project.as_path() == project
                && checked.status == Status::Ready
        })
    }
}

impl Sidebar {
    pub(crate) fn check_account(&mut self, cx: &mut Context<Action>) {
        self.setup_event(Event::Start(Operation::Initial), cx);
    }

    pub(crate) fn setup_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let event = match event {
            Event::Terminal {
                provider,
                command: Some(command),
            } => {
                return self.terminal_event(
                    crate::terminal::Event::Prefilled {
                        title: format!("{} setup", provider.label()),
                        command,
                    },
                    cx,
                );
            }
            Event::Terminal { .. } => return,
            Event::Configure => {
                if self.dock.runtimes.available() && self.offers_configure() {
                    self.open_runtime_settings(cx);
                }
                return;
            }
            Event::Switch(model) => {
                let offered = self
                    .setup_offer(&self.threads[&self.current])
                    .alternative
                    .is_some_and(|alt| alt.model_id == model);
                if offered {
                    self.switch_thread_model(model, cx);
                    self.schedule_checkpoint(cx, false);
                }
                return;
            }
            event => event,
        };
        let terminal = self.terminal.available();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = &self.threads[&self.current];
        if live.missing_project(thread) {
            cx.cancel(CHECK);
            if let Some(account) = live.account.as_mut() {
                account.current = None;
                account.pending = None;
            }
            return;
        }
        let Some(account) = live.account.as_mut() else {
            return;
        };
        match event {
            Event::Start(operation) => account.start(Target::of(thread), operation, cx),
            Event::Finished(checked) => {
                account.finish(checked);
                account.find_agents(&self.dock.runtimes, thread, cx);
                if let Some(key) = account.watching.clone() {
                    if account.status(&key) != Some(Status::Needs(CliSetupStep::Install)) {
                        account.watching = None;
                        cx.cancel(WATCH);
                    }
                }
                let ready: Vec<String> =
                    self.threads
                        .iter()
                        .filter(|(_, t)| {
                            live.conversations.get(&t.key).is_some_and(|c| {
                                c.running.is_none() && !c.held && !c.queue.is_empty()
                            }) && live.can_send(t)
                        })
                        .map(|(id, _)| id.clone())
                        .collect();
                for id in ready {
                    if let Some(thread) = self.threads.get_mut(&id) {
                        live.drain(&id, thread, cx);
                    }
                }
            }
            Event::Copy => {
                let key = Target::of(thread).key();
                if let Some(command) = account
                    .command(&key)
                    .filter(|_| account.current.as_ref() == Some(&key) && account.pending.is_none())
                {
                    account.copy_result = Some(cx.copy_text(&command));
                    cx.after(
                        COPY,
                        std::time::Duration::from_millis(1_500),
                        Action::Setup(Event::ClearCopy),
                    );
                }
            }
            Event::ClearCopy => account.copy_result = None,
            Event::Agents(project, ready) => {
                account.agents.insert(project, ready);
            }
            Event::OpenTerminal => account.open_terminal(Target::of(thread), terminal, cx),
            Event::Watch(count) => account.watch(Target::of(thread), count, cx),
            Event::Terminal { .. } | Event::Configure | Event::Switch(_) => {}
        }
    }
}

const WATCH_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(INSTALL_WATCH_INTERVAL_MS);

pub(crate) fn account_model_changed() -> Action {
    Action::Setup(Event::Start(Operation::Initial))
}

#[cfg(test)]
mod tests;
