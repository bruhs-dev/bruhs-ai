use super::{Action, Sidebar};
use bruhs_models::{
    agent::AgentProvider,
    logic::cli_login::{CliSetup, CliSetupStep, SetupNote},
};
use peel::{button, column, label, row, Context, ControlStyle, Rgb, View};
use std::{collections::HashMap, future::Future, path::PathBuf, pin::Pin};

fn wrapped_lines(text: &str, width: f64) -> u16 {
    let mut used = 0.;
    let mut lines = 1u16;
    for word in text.split_whitespace() {
        let points = 8. * f64::from(u16::try_from(word.chars().count()).unwrap_or(u16::MAX));
        if used > 0. && used + 8. + points > width {
            lines = lines.saturating_add(1);
            used = points;
        } else {
            used += points + if used == 0. { 0. } else { 8. };
        }
    }
    lines
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Initial,
    Recheck,
    Login,
    InstallGuide,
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
}

impl From<Status> for Checked {
    fn from(status: Status) -> Self {
        Self {
            status,
            command: None,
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
                cx.cancel("account-setup");
            }
            self.current = Some(key.clone());
            self.unchanged = false;
            self.copy_result = None;
            cx.cancel("setup-copy");
        } else if self.pending.is_some() {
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
        self.unchanged = false;
        self.copy_result = None;
        cx.cancel("setup-copy");
        let future = (self.check)(target, operation);
        cx.local("account-setup", async move {
            Action::Setup(Event::Finished(future.await))
        });
    }

    fn finish(&mut self, mut checked: Checked) {
        let (Some(operation), Some(key)) = (self.pending.take(), self.current.clone()) else {
            return;
        };
        let before = self.status(&key);
        if before == Some(Status::Needs(CliSetupStep::SignInIncomplete))
            && checked.status == Status::Needs(CliSetupStep::SignIn)
        {
            checked.status = Status::Needs(CliSetupStep::SignInIncomplete);
        }
        self.unchanged = operation == Operation::Recheck && before == Some(checked.status);
        self.known.insert(key, checked);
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

    fn command_row(
        copy_result: Option<bool>,
        enabled: bool,
        command: String,
        surface: Rgb,
        height: u16,
    ) -> View<Action> {
        let theme = crate::appearance::theme();
        let mac = cfg!(target_os = "macos");
        let (title, icon) = match copy_result {
            Some(true) => ("Copied", crate::icons::CHECK),
            Some(false) => ("Retry copy", crate::icons::COPY),
            None => ("Copy command", crate::icons::COPY),
        };
        let icon_only = mac && copy_result != Some(false);
        let text = label("setup-command", command)
            .height(if height == 30 { 16 } else { height - 4 })
            .control_style(ControlStyle {
                wrap_label: true,
                text: peel::TextStyle {
                    size: 12,
                    ..theme.body
                },
                ..Default::default()
            });
        let copy = button("setup-copy", title, Action::Setup(Event::Copy))
            .enabled(enabled)
            .width(if icon_only { 28 } else { 112 })
            .height(28)
            .control_style(ControlStyle {
                text: theme.secondary,
                icon_only,
                svg: icon_only.then(|| crate::appearance::icon(icon, "").bytes),
                ..Default::default()
            });
        row([peel::spacer().width(4), text, copy])
            .center_items()
            .gap(4)
            .height(height)
            .background(crate::appearance::overlay(surface, theme.window, 50))
            .corner_radius(12)
    }

    pub(crate) fn banner(&self, thread: &crate::Thread, pane_width: f64) -> Option<View<Action>> {
        let key = Target::of(thread).key();
        let provider = key.provider;
        let setup = CliSetup::for_provider(provider)?;
        let status = self.status(&key);
        let pending = self.pending_for(&key);
        let current = self.current.as_ref() == Some(&key);
        let unchanged = self.unchanged && current;
        let step = match (pending, status) {
            (Some(Operation::Login), _) if !provider.is_external() => Some(CliSetupStep::SigningIn),
            (_, Some(Status::Ready)) => return None,
            (_, Some(Status::GuideFailed)) => Some(CliSetupStep::InstallGuide),
            (_, Some(Status::Needs(step))) => Some(step),
            _ => None,
        };
        let inline_sign_in = step == Some(CliSetupStep::SignIn)
            && !unchanged
            && pane_width
                >= if cfg!(target_os = "macos") {
                    376.
                } else {
                    464.
                };
        let tight = cfg!(target_os = "macos") && inline_sign_in && pane_width < 476.;
        let text_width = pane_width - (24. + 26. + 38. + 192. + 12. + 8.);
        let narrow = pane_width < 660. && !inline_sign_in;
        let (title, detail) = if let Some(step) = step {
            let detail = if status == Some(Status::GuideFailed) {
                "Couldn’t open the install guide.".to_owned()
            } else {
                step.detail(setup, "on this computer").unwrap_or_default()
            };
            (step.title(setup), detail)
        } else if status == Some(Status::Disabled) {
            (
                format!("{} is disabled", provider.label()),
                "Check the provider settings for this project.".into(),
            )
        } else {
            (format!("Checking {}…", provider.label()), String::new())
        };
        let theme = crate::appearance::theme();
        let prose = crate::appearance::prose();
        let surface =
            crate::appearance::overlay(theme.window, Rgb::from_hex(prose.palette.surface[2]), 75);
        let ring = crate::appearance::overlay(surface, Rgb(255, 255, 255), 10);
        let secondary = peel::TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
            ..theme.secondary
        };
        let title_height = if tight {
            20 * wrapped_lines(&title, text_width)
        } else {
            20
        };
        let mut lines = vec![label("setup-title", title)
            .height(title_height)
            .control_style(ControlStyle {
                wrap_label: tight,
                text: peel::TextStyle {
                    font: prose.strong,
                    ..theme.body
                },
                ..Default::default()
            })];
        let mut text_height = title_height;
        if !detail.is_empty() {
            let detail_height = if tight {
                18 * wrapped_lines(&detail, text_width)
            } else if narrow || (inline_sign_in && pane_width < 590.) {
                36
            } else {
                18
            };
            text_height += detail_height + 2;
            lines.push(
                label("setup-detail", detail)
                    .height(detail_height)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: secondary,
                        ..Default::default()
                    }),
            );
        }
        if let Some(step) = step.filter(|_| unchanged) {
            let note_height = if pane_width < 400. { 36 } else { 18 };
            text_height += note_height + 2;
            lines.push(
                label("setup-note", step.note(SetupNote::Unchanged))
                    .height(note_height)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: peel::TextStyle {
                            size: 12,
                            ..theme.body
                        },
                        ..Default::default()
                    }),
            );
        }
        let text = column(lines).gap(2);
        let label_drop = if cfg!(target_os = "macos") && inline_sign_in {
            2
        } else {
            0
        };
        let text = if cfg!(target_os = "macos") && !narrow {
            let mark = crate::model_picker::provider_mark(provider).bytes;
            let image = label("setup-provider", provider.label())
                .control_style(ControlStyle {
                    svg: Some(mark),
                    text: secondary,
                    ..Default::default()
                })
                .width(28)
                .height(28)
                .padding(6)
                .background(crate::appearance::overlay(
                    surface,
                    secondary.foreground.unwrap_or(theme.window),
                    12,
                ))
                .corner_radius(6);
            if label_drop > 0 {
                row([
                    column([peel::spacer().height(label_drop), image])
                        .gap(0)
                        .width(28),
                    column([peel::spacer().height(2 * label_drop), text]).gap(0),
                ])
                .gap(8)
            } else {
                row([image, text]).gap(10)
            }
        } else {
            text
        };
        let mut controls = Vec::new();
        let primary = match step {
            Some(CliSetupStep::Install | CliSetupStep::InstallGuide) => {
                Some(("setup-guide", "Install guide", Operation::InstallGuide, 128))
            }
            Some(CliSetupStep::SignInIncomplete) => {
                Some(("setup-login", "Try sign-in again", Operation::Login, 150))
            }
            Some(CliSetupStep::SignIn) => Some(("setup-login", "Sign in", Operation::Login, 72)),
            _ => None,
        };
        if let Some((key, title, operation, width)) = primary {
            controls.push(
                button(key, title, Action::Setup(Event::Start(operation)))
                    .width(width)
                    .enabled(pending.is_none())
                    .control_style(ControlStyle {
                        text: peel::TextStyle {
                            foreground: Some(theme.window),
                            ..theme.body
                        },
                        ..Default::default()
                    })
                    .height(if narrow { 36 } else { 28 })
                    .background(Rgb::from_hex(prose.palette.accent[4]))
                    .corner_radius(8),
            );
        }
        controls.push(
            button(
                "setup-check",
                if pending == Some(Operation::Recheck) {
                    "Checking…"
                } else {
                    "Check again"
                },
                Action::Setup(Event::Start(Operation::Recheck)),
            )
            .enabled(pending.is_none())
            .control_style(ControlStyle {
                text: theme.body,
                svg: Some(crate::appearance::icon(crate::icons::REFRESH, "").bytes),
                svg_size: Some(12),
                ..Default::default()
            })
            .width(120)
            .height(if narrow { 36 } else { 28 }),
        );
        let command = self
            .command(&key)
            .filter(|_| pending != Some(Operation::Login));
        let (content, height) = if let Some(command) = command {
            let command_height = if narrow && command.len() > 18 { 58 } else { 30 };
            let copy_result = self.copy_result.filter(|_| current);
            let command = Self::command_row(
                copy_result,
                pending.is_none(),
                command,
                surface,
                command_height,
            );
            let text_height = text_height.max(28);
            if narrow {
                (
                    column([
                        text.height(text_height),
                        command,
                        row(controls).gap(4).height(36),
                    ])
                    .gap(6),
                    text_height + command_height + 36 + 12 + 18,
                )
            } else {
                (
                    column([
                        text.height(text_height),
                        row(std::iter::once(command).chain(controls))
                            .gap(8)
                            .height(30)
                            .center_items(),
                    ])
                    .gap(10),
                    text_height + 30 + 10 + 26,
                )
            }
        } else if narrow {
            (
                column([text, row(controls).gap(4).height(36)]).gap(4),
                text_height.max(46) + 58,
            )
        } else {
            (
                row(std::iter::once(text).chain(controls))
                    .center_items()
                    .gap(6),
                text_height.max(28) + 26,
            )
        };
        let padding = if narrow { 8 } else { 12 };
        Some(
            column([content
                .padding_xy(padding, padding - label_drop)
                .background(surface)
                .corner_radius(13)])
            .padding(1)
            .height(height)
            .background(ring)
            .corner_radius(14),
        )
    }
}

impl Sidebar {
    pub(crate) fn check_account(&mut self, cx: &mut Context<Action>) {
        self.setup_event(Event::Start(Operation::Initial), cx);
    }

    pub(crate) fn setup_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = &self.threads[&self.current];
        if live.missing_project(thread) {
            cx.cancel("account-setup");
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
                        "setup-copy",
                        std::time::Duration::from_millis(1_500),
                        Action::Setup(Event::ClearCopy),
                    );
                }
            }
            Event::ClearCopy => account.copy_result = None,
        }
    }
}

pub(crate) fn account_model_changed() -> Action {
    Action::Setup(Event::Start(Operation::Initial))
}

#[cfg(test)]
mod tests;
