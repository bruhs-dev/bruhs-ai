use super::*;
use bruhs_models::logic::cli_login::SwitchAlternative;
use bruhs_ui::controls::{ButtonStyle as Tone, Controls};
use peel::{button, column, label, row, ControlStyle, Rgb, View};

const ALTERNATIVES: [AgentProvider; 6] = [
    AgentProvider::Claude,
    AgentProvider::Codex,
    AgentProvider::Cursor,
    AgentProvider::Antigravity,
    AgentProvider::Grok,
    AgentProvider::OpenCode,
];
const ACTION_GAP: u16 = 4;

fn acp_instance(model: &str) -> Option<&str> {
    bruhs_models::agent_extensions::kiro_model(model).map(|(instance, _)| instance)
}

fn external_link() -> Option<(&'static [u8], u16)> {
    Some((
        crate::appearance::icon(crate::icons::EXTERNAL_LINK, "").bytes,
        12,
    ))
}

#[derive(Default)]
pub(crate) struct Offer {
    pub(crate) terminal: bool,
    pub(crate) configure: bool,
    pub(crate) alternative: Option<SwitchAlternative>,
}

struct Control {
    key: peel::Key,
    title: String,
    event: Event,
    width: u16,
    tone: Tone,
    enabled: bool,
}

impl Control {
    fn new(key: peel::Key, title: impl Into<String>, event: Event, tone: Tone) -> Self {
        let title = title.into();
        Self {
            key,
            width: Controls::small_width(&title, key == "setup-check"),
            title,
            event,
            tone,
            enabled: true,
        }
    }

    fn width(mut self, width: u16) -> Self {
        self.width = width;
        self
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn view(self, height: u16, surface: Rgb) -> View<Action> {
        let controls = crate::appearance::controls();
        let icon = (self.key == "setup-check")
            .then(|| crate::appearance::icon(crate::icons::REFRESH, "").bytes);
        let view = controls
            .small_button(
                self.key,
                &self.title,
                icon,
                Action::Setup(self.event),
                self.tone,
                surface,
            )
            .width(self.width)
            .height(height)
            .enabled(self.enabled);
        let view = if self.key == "setup-guide" {
            view.control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(controls.theme.window),
                    ..controls.small
                },
                accessory: external_link(),
                ..Default::default()
            })
        } else {
            view
        };
        view.accessibility(self.title)
    }
}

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

fn controls(step: Option<CliSetupStep>, pending: Option<Operation>, offer: &Offer) -> Vec<Control> {
    let idle = matches!(pending, None | Some(Operation::Watch));
    let mut controls = Vec::new();
    match step {
        Some(step @ (CliSetupStep::Install | CliSetupStep::TerminalSetup)) if offer.terminal => {
            let title = if step == CliSetupStep::Install {
                "Install"
            } else {
                "Open Terminal"
            };
            controls.push(Control::new(
                "setup-terminal",
                title,
                Event::OpenTerminal,
                Tone::Primary,
            ));
        }
        Some(CliSetupStep::ConfigureAcp) if offer.configure => controls.push(Control::new(
            "setup-configure",
            "Configure agent",
            Event::Configure,
            Tone::Primary,
        )),
        Some(CliSetupStep::SignIn) => controls.push(
            Control::new(
                "setup-login",
                "Sign in",
                Event::Start(Operation::Login),
                Tone::Primary,
            )
            .enabled(pending.is_none()),
        ),
        Some(CliSetupStep::SignInIncomplete) => controls.push(
            Control::new(
                "setup-login",
                "Try sign-in again",
                Event::Start(Operation::Login),
                Tone::Primary,
            )
            .enabled(pending.is_none()),
        ),
        _ => {}
    }
    let title = if pending == Some(Operation::Recheck) {
        "Checking…"
    } else {
        "Check again"
    };
    let tone = if step == Some(CliSetupStep::CheckFailed) {
        Tone::Primary
    } else {
        Tone::Ghost
    };
    controls.push(
        Control::new("setup-check", title, Event::Start(Operation::Recheck), tone)
            .width(Controls::small_width("Check again", true))
            .enabled(idle && step != Some(CliSetupStep::SigningIn)),
    );
    if let Some(alternative) = offer
        .alternative
        .as_ref()
        .filter(|_| step != Some(CliSetupStep::SigningIn))
    {
        controls.push(Control::new(
            "setup-switch",
            alternative.button_label(),
            Event::Switch(alternative.model_id.clone()),
            Tone::Ghost,
        ));
    }
    if step == Some(CliSetupStep::InstallGuide) {
        controls.push(
            Control::new(
                "setup-guide",
                "Install guide",
                Event::Start(Operation::InstallGuide),
                Tone::Primary,
            )
            .width(128)
            .enabled(idle),
        );
    }
    controls
}

impl Account {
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

    fn note(&self, key: &Key, step: Option<CliSetupStep>) -> Option<SetupNote> {
        let current = self.current.as_ref() == Some(key);
        if !current || self.pending_for(key) == Some(Operation::Recheck) {
            None
        } else if self.unchanged {
            step.map(|_| SetupNote::Unchanged)
        } else if self.watching.as_ref() == Some(key) && step == Some(CliSetupStep::Install) {
            Some(SetupNote::Watching)
        } else {
            None
        }
    }

    pub(crate) fn banner(
        &self,
        thread: &crate::Thread,
        pane_width: f64,
        offer: &Offer,
    ) -> Option<View<Action>> {
        let key = Target::of(thread).key();
        let provider = key.provider;
        let setup = CliSetup::for_provider(provider)?;
        let status = self.status(&key);
        let pending = self.pending_for(&key);
        let current = self.current.as_ref() == Some(&key);
        let step = match (pending, status) {
            (Some(Operation::Login), _) if !provider.is_external() => Some(CliSetupStep::SigningIn),
            (_, Some(Status::Ready)) => return None,
            (_, Some(Status::GuideFailed)) => Some(CliSetupStep::InstallGuide),
            (_, Some(Status::Needs(step))) => Some(step),
            _ => None,
        };
        let note = self.note(&key, step);
        let controls = controls(step, pending, offer);
        let action_width = controls
            .iter()
            .map(|c| c.width)
            .reduce(|a, b| a.saturating_add(ACTION_GAP).saturating_add(b))
            .unwrap_or(0);
        let paired = Controls::small_width("Sign in", false)
            + ACTION_GAP
            + Controls::small_width("Check again", true);
        let extra = f64::from(action_width.saturating_sub(paired));
        let inline_sign_in = step == Some(CliSetupStep::SignIn)
            && note.is_none()
            && pane_width
                >= extra
                    + if cfg!(target_os = "macos") {
                        376.
                    } else {
                        464.
                    };
        let tight = cfg!(target_os = "macos") && inline_sign_in && pane_width < 476. + extra;
        let text_width = pane_width - (24. + 26. + 38. + f64::from(paired) + 10. + 8.) - extra;
        let narrow = pane_width < 660. && !inline_sign_in;
        let guide_failed = self.guide_failed.as_ref() == Some(&key);
        let (title, detail) = if let Some(step) = step {
            let detail = if status == Some(Status::GuideFailed) || guide_failed {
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
        let error = self
            .known
            .get(&key)
            .and_then(|checked| checked.error.as_deref())
            .filter(|_| {
                matches!(
                    step,
                    Some(
                        CliSetupStep::CheckFailed
                            | CliSetupStep::ConfigureAcp
                            | CliSetupStep::TerminalSetup
                    )
                )
            });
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
            } else if narrow || (inline_sign_in && pane_width < 590. + extra) {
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
        if let Some(error) = error {
            let room = if narrow {
                pane_width - 40.
            } else {
                pane_width - 100.
            };
            let error_height = 18 * wrapped_lines(error, room).min(2);
            text_height += error_height + 2;
            lines.push(
                label("setup-error", error)
                    .height(error_height)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: peel::TextStyle {
                            size: 12,
                            foreground: Some(crate::appearance::fruit(
                                bruhs_ui::tokens::DURIAN_200_DARK,
                                0x5c3c04,
                            )),
                            ..theme.body
                        },
                        ..Default::default()
                    }),
            );
        }
        if let (Some(note), Some(step)) = (note, step) {
            let note_height = if pane_width < 400. { 36 } else { 18 };
            text_height += note_height + 2;
            lines.push(
                label("setup-note", step.note(note))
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
        let text = if step == Some(CliSetupStep::Install) {
            let guide = Control::new(
                "setup-guide",
                "Install guide",
                Event::Start(Operation::InstallGuide),
                Tone::Ghost,
            )
            .width(128)
            .enabled(matches!(pending, None | Some(Operation::Watch)))
            .view(28, surface);
            row([
                text,
                guide.control_style(ControlStyle {
                    text: secondary,
                    accessory: external_link(),
                    accessibility_label: Some("Install guide".into()),
                    ..Default::default()
                }),
            ])
            .gap(8)
        } else {
            text
        };
        let control_height = if narrow { 36 } else { 28 };
        let controls: Vec<_> = controls
            .into_iter()
            .map(|c| c.view(control_height, surface))
            .collect();
        let command = self
            .command(&key)
            .filter(|_| pending != Some(Operation::Login));
        let (content, height) = if let Some(command) = command {
            let command_height = if narrow && command.len() > 18 { 58 } else { 30 };
            let copy_result = self.copy_result.filter(|_| current);
            let command = Self::command_row(
                copy_result,
                matches!(pending, None | Some(Operation::Watch)),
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
                        row(controls).gap(ACTION_GAP).height(36),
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
                column([text, row(controls).gap(ACTION_GAP).height(36)]).gap(4),
                text_height.max(46) + 58,
            )
        } else {
            (
                row([
                    text,
                    row(controls)
                        .width(action_width)
                        .gap(ACTION_GAP)
                        .center_items()
                        .height(control_height),
                ])
                .center_items()
                .gap(10),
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

impl Account {
    pub(super) fn built_in_alternative(
        &self,
        runtimes: &crate::dock::settings::providers::Runtimes,
        thread: &crate::Thread,
    ) -> Option<AgentProvider> {
        let current = AgentProvider::for_model(&thread.model.id);
        let project = std::path::Path::new(thread.reply.project_path());
        ALTERNATIVES
            .into_iter()
            .filter(|&candidate| candidate != current && runtimes.enabled(candidate))
            .filter(|&candidate| !self.disabled_in(candidate, project))
            .find(|&candidate| {
                self.ready_elsewhere(candidate, project) || runtimes.ready(candidate)
            })
    }
}

impl Sidebar {
    pub(crate) fn setup_offer(&self, thread: &crate::Thread) -> Offer {
        let Some(account) = self.live.as_ref().and_then(|live| live.account.as_ref()) else {
            return Offer::default();
        };
        let runtimes = &self.dock.runtimes;
        let alternative = account
            .built_in_alternative(runtimes, thread)
            .and_then(|candidate| {
                candidate
                    .default_model()
                    .map(|model| SwitchAlternative::new(model, candidate.label()))
            })
            .or_else(|| {
                let current = acp_instance(&thread.model.id);
                account
                    .agents
                    .get(&Target::of(thread).project)?
                    .iter()
                    .find(|agent| acp_instance(&agent.model_id) != current)
                    .cloned()
            });
        Offer {
            terminal: account.host.is_some() && self.terminal.available(),
            configure: runtimes.available(),
            alternative,
        }
    }

    pub(super) fn offers_configure(&self) -> bool {
        let thread = &self.threads[&self.current];
        self.live
            .as_ref()
            .and_then(|live| live.account.as_ref())
            .and_then(|account| account.step(&Target::of(thread).key()))
            == Some(CliSetupStep::ConfigureAcp)
    }
}
