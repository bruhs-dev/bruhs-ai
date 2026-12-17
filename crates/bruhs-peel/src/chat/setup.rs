use super::{Action, Sidebar};
use bruhs_models::{
    agent::AgentProvider,
    logic::cli_login::{CliSetup, CliSetupStep, SetupNote},
};
use peel::{button, column, label, row, Context, ControlStyle, Rgb, View};
use std::{future::Future, path::PathBuf, pin::Pin};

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

#[derive(Clone)]
pub(crate) enum Event {
    Start(Operation),
    Finished(Status),
    Copy,
    ClearCopy,
}

type Check = Pin<Box<dyn Future<Output = Status>>>;
pub struct Account {
    check: Box<dyn Fn(PathBuf, Operation) -> Check>,
    project: Option<PathBuf>,
    status: Option<Status>,
    pending: Option<Operation>,
    unchanged: bool,
    copy_result: Option<bool>,
}

impl Account {
    /// The returned future belongs to the window. Dropping it must cancel
    /// any pending probe or interactive child process.
    pub fn new<F: Future<Output = Status> + 'static>(
        check: impl Fn(PathBuf, Operation) -> F + 'static,
    ) -> Self {
        Self {
            check: Box::new(move |path, op| Box::pin(check(path, op))),
            project: None,
            status: None,
            pending: None,
            unchanged: false,
            copy_result: None,
        }
    }

    fn start(&mut self, project: PathBuf, operation: Operation, cx: &mut Context<Action>) {
        if self.project.as_ref() == Some(&project) {
            if operation == Operation::Initial || self.pending.is_some() {
                return;
            }
            if operation == Operation::InstallGuide
                && !matches!(
                    self.status,
                    Some(
                        Status::Needs(CliSetupStep::Install | CliSetupStep::InstallGuide)
                            | Status::GuideFailed
                    )
                )
            {
                return;
            }
            if operation == Operation::Login
                && !matches!(
                    self.status,
                    Some(Status::Needs(
                        CliSetupStep::SignIn | CliSetupStep::SignInIncomplete
                    ))
                )
            {
                return;
            }
        } else {
            self.status = None;
            self.project = Some(project.clone());
        }
        self.pending = Some(operation);
        self.unchanged = false;
        self.copy_result = None;
        cx.cancel("setup-copy");
        let future = (self.check)(project, operation);
        cx.local("account-setup", async move {
            Action::Setup(Event::Finished(future.await))
        });
    }

    fn finish(&mut self, mut status: Status) {
        if self.status == Some(Status::Needs(CliSetupStep::SignInIncomplete))
            && status == Status::Needs(CliSetupStep::SignIn)
        {
            status = Status::Needs(CliSetupStep::SignInIncomplete);
        }
        self.unchanged =
            self.pending.take() == Some(Operation::Recheck) && self.status == Some(status);
        self.status = Some(status);
    }

    pub(super) fn ready_for(&self, path: &str) -> bool {
        self.can_send()
            && self.pending.is_none()
            && self.project.as_deref() == Some(std::path::Path::new(path))
    }

    pub(super) fn can_send(&self) -> bool {
        self.status == Some(Status::Ready)
    }

    fn command(&self, provider: AgentProvider) -> Option<String> {
        let Status::Needs(step) = self.status? else {
            return None;
        };
        step.command(CliSetup::for_provider(provider)?)
    }

    fn command_row(&self, command: String, surface: Rgb, height: u16) -> View<Action> {
        let theme = crate::appearance::theme();
        let mac = cfg!(target_os = "macos");
        let (title, icon) = match self.copy_result {
            Some(true) => ("Copied", crate::icons::CHECK),
            Some(false) => ("Retry copy", crate::icons::COPY),
            None => ("Copy command", crate::icons::COPY),
        };
        let icon_only = mac && self.copy_result != Some(false);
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
            .enabled(self.pending.is_none())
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

    pub(crate) fn banner(&self, provider: AgentProvider, pane_width: f64) -> Option<View<Action>> {
        let setup = CliSetup::for_provider(provider)?;
        let step = match (self.pending, self.status) {
            (Some(Operation::Login), _) => Some(CliSetupStep::SigningIn),
            (_, Some(Status::Ready)) => return None,
            (_, Some(Status::GuideFailed)) => Some(CliSetupStep::InstallGuide),
            (_, Some(Status::Needs(step))) => Some(step),
            _ => None,
        };
        let inline_sign_in = step == Some(CliSetupStep::SignIn)
            && !self.unchanged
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
            let detail = if self.status == Some(Status::GuideFailed) {
                "Couldn’t open the install guide.".to_owned()
            } else {
                step.detail(setup, "on this computer").unwrap_or_default()
            };
            (step.title(setup), detail)
        } else if self.status == Some(Status::Disabled) {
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
        if let Some(step) = step.filter(|_| self.unchanged) {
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
            let mark: &'static [u8] = match provider {
                AgentProvider::Claude => {
                    include_bytes!("../../../bruhs-desktop/assets/logos/claude.svg")
                }
                _ => include_bytes!("../../../bruhs-desktop/assets/logos/openai.svg"),
            };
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
                    .enabled(self.pending.is_none())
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
                if self.pending == Some(Operation::Recheck) {
                    "Checking…"
                } else {
                    "Check again"
                },
                Action::Setup(Event::Start(Operation::Recheck)),
            )
            .enabled(self.pending.is_none())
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
            .command(provider)
            .filter(|_| self.pending != Some(Operation::Login));
        let (content, height) = if let Some(command) = command {
            let command_height = if narrow && command.len() > 18 { 58 } else { 30 };
            let command = self.command_row(command, surface, command_height);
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
        if live.missing_project(&self.threads[&self.current]) {
            cx.cancel("account-setup");
            if let Some(account) = live.account.as_mut() {
                account.project = None;
                account.pending = None;
                account.status = None;
            }
            return;
        }
        let Some(account) = live.account.as_mut() else {
            return;
        };
        match event {
            Event::Start(operation) => account.start(
                self.threads[&self.current].reply.project_path().into(),
                operation,
                cx,
            ),
            Event::Finished(status) => account.finish(status),
            Event::Copy => {
                let provider = AgentProvider::for_model(&self.threads[&self.current].model.id);
                if let Some(command) = account
                    .command(provider)
                    .filter(|_| account.pending.is_none())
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
