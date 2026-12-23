use super::*;
use bruhs_ui::controls::ButtonStyle;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    Guide,
    Install,
    Login,
    Terminal,
}

#[derive(Clone)]
pub(crate) enum Event {
    Start(AgentProvider, Task),
    Finished(AgentProvider, Task, Result<Option<String>, &'static str>),
}

#[derive(Default)]
pub(super) struct State {
    pending: Option<(AgentProvider, Task)>,
    failed: Option<AgentProvider>,
    pub(super) notice: Option<&'static str>,
    left: bool,
}

impl State {
    pub(super) fn leave(&mut self) {
        self.notice = None;
        self.failed = None;
        self.left = true;
    }

    pub(super) fn busy(&self, provider: AgentProvider) -> bool {
        self.pending.is_some_and(|(p, _)| p == provider)
    }
}

impl Task {
    fn terminal(self) -> bool {
        matches!(self, Self::Install | Self::Terminal)
    }
    fn run(self, host: &dyn RuntimeHost, p: AgentProvider) -> Result<Option<String>, &'static str> {
        if !host.disabled().is_ok_and(|disabled| !disabled.contains(&p)) {
            return Err("Provider settings changed. Refresh before continuing.");
        }
        match self {
            Self::Guide => host
                .open_guide(p)
                .then_some(None)
                .ok_or("Couldn’t open the install guide."),
            Self::Login => host
                .sign_in(p)
                .then_some(None)
                .ok_or("Sign-in didn’t finish. Try again or use the terminal."),
            Self::Install | Self::Terminal => host
                .setup_command(p, self == Self::Terminal)
                .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
                .map(Some)
                .ok_or("No terminal command is available for this provider."),
        }
    }
}

impl Runtimes {
    fn offered(&self, p: AgentProvider, task: Task) -> bool {
        if self.selected != p
            || !self.enabled(p)
            || self.read_error.is_some()
            || !self.host.as_ref().is_some_and(|h| h.offers_setup())
        {
            return false;
        }
        let Some(check) = self.checks.iter().find(|c| c.provider == p) else {
            return false;
        };
        if check.state == RuntimeState::NotInstalled {
            return matches!(task, Task::Guide | Task::Install);
        }
        let external = p.is_external();
        let needs = match check.state {
            RuntimeState::SignedOut | RuntimeState::Installed => true,
            RuntimeState::NeedsSetup => p == AgentProvider::Antigravity && check.models.is_none(),
            RuntimeState::Failed => external && check.version.is_some(),
            _ => false,
        };
        needs
            && match task {
                Task::Login => !external,
                Task::Terminal => external || self.setup.failed == Some(p),
                _ => false,
            }
    }

    pub(super) fn setup_controls(
        &self,
        detail: &mut Vec<View<Action>>,
        width: f64,
        terminal: bool,
    ) {
        let p = self.selected;
        let mut buttons = vec![];
        for task in [Task::Guide, Task::Install, Task::Login, Task::Terminal] {
            if !self.offered(p, task) {
                continue;
            }
            let (key, label) = match task {
                Task::Guide => ("provider-guide", "Install guide"),
                Task::Install => ("provider-install", "Install"),
                Task::Login => (
                    "provider-sign-in",
                    if self.setup.pending == Some((p, Task::Login)) {
                        "Signing in…"
                    } else {
                        "Sign in"
                    },
                ),
                Task::Terminal if p.is_external() => (
                    "provider-sign-in",
                    if p == AgentProvider::OpenCode {
                        "Set up"
                    } else {
                        "Sign in"
                    },
                ),
                Task::Terminal => ("provider-terminal", "Use terminal"),
            };
            let mut button = appearance::controls()
                .small_button(
                    key,
                    label,
                    None,
                    change(Change::Setup(Event::Start(p, task))),
                    if task == Task::Guide {
                        ButtonStyle::Ghost
                    } else {
                        ButtonStyle::Outline
                    },
                    appearance::theme().surface,
                )
                .accessibility(format!("{label} {}", p.label()))
                .enabled(
                    !self.saving
                        && !self.checking
                        && self.setup.pending.is_none()
                        && (!task.terminal() || terminal),
                );
            if width < 520. {
                button = button.height(30);
            }
            buttons.push(button);
        }
        if !buttons.is_empty() {
            detail.push(spacer().height(8));
            if width < 520. {
                detail.extend(buttons);
            } else {
                detail.push(row(buttons).gap(6).height(30));
            }
        }
    }
}

impl Sidebar {
    pub(super) fn provider_setup(&mut self, event: Event, cx: &mut Context<Action>) {
        let visible = self.dock.settings.providers
            && self.dock.settings.custom_provider.is_none()
            && matches!(self.dock.overlay, Overlay::Settings(_))
            && self.dock.roles.choosing.is_none();
        let r = &mut self.dock.runtimes;
        match event {
            Event::Start(p, task) => {
                if !visible
                    || r.saving
                    || r.checking
                    || r.setup.pending.is_some()
                    || !r.offered(p, task)
                    || (task.terminal() && !self.terminal.available())
                {
                    return;
                }
                let Some(host) = r.host.clone() else { return };
                r.setup.pending = Some((p, task));
                r.setup.notice = None;
                r.setup.left = false;
                cx.latest("provider-setup", move || {
                    change(Change::Setup(Event::Finished(p, task, task.run(&*host, p))))
                });
            }
            Event::Finished(p, task, result) if r.setup.pending == Some((p, task)) => {
                r.setup.pending = None;
                let active = visible && !r.setup.left && r.offered(p, task);
                match result {
                    Ok(Some(command)) if active && self.terminal.available() => {
                        self.workspace_action(super::Event::Close, cx);
                        if self.dock.page != Page::Terminal {
                            self.workspace_action(super::Event::Chat, cx);
                        }
                        self.terminal_event(
                            crate::terminal::Event::Prefilled {
                                title: format!("{} setup", p.label()),
                                command,
                            },
                            cx,
                        );
                    }
                    Ok(None) if task == Task::Login => {
                        r.setup.failed = None;
                        r.check(cx);
                        self.recheck_account(p, cx);
                        if active {
                            cx.announce(&format!("Signed in to {}.", p.label()));
                            self.dock.runtimes.focus_selected(cx);
                        }
                    }
                    Err(message) if active => {
                        if task == Task::Login {
                            r.setup.failed = Some(p);
                        }
                        r.setup.notice = Some(message);
                        cx.announce(message);
                        r.focus_selected(cx);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
