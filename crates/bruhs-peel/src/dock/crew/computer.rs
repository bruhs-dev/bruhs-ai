use super::*;
pub(super) mod live;
use bruhs_models::local_tools::{ComputerRequest as Command, ComputerState};
use std::time::Duration;

const STATUS: Key = "crew-computer-read";
const POLL: Key = "crew-computer-poll";
const APPLY: Key = "crew-computer-change";

#[derive(Default)]
pub(super) struct Computer {
    revision: u64,
    state: Option<Arc<ComputerState>>,
    busy: bool,
    changing: bool,
    error: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Event {
    Live(live::Message),
    Read(u64),
    Change(u64, Command),
    Result(u64, Result<Arc<ComputerState>, String>),
}

fn action(event: Event) -> Action {
    edit(Edit::Computer(event))
}

fn gate(snapshot: &ReactiveSnapshot, agent: &str) -> ComputerGate {
    computer_gate(Some(snapshot), agent, Some(snapshot.protocol))
}

fn allowed(state: &ComputerState, command: Command) -> bool {
    let controls = computer_controls(Some(state), true, true, true);
    match command {
        Command::Open => controls.open,
        Command::Close => controls.close,
        Command::OpenWindow => controls.window,
        Command::TakeControl => controls.take,
        Command::HandBack => controls.hand_back,
    }
}

fn checked(state: ComputerState, id: &str) -> Result<ComputerState, String> {
    if state.agent_id != id
        || state
            .session_id
            .as_ref()
            .is_some_and(|s| s.trim().is_empty())
    {
        return Err("The browser belongs to a different session. Refresh Crew.".into());
    }
    Ok(state)
}

fn change(
    host: &dyn AutomationHost,
    before: &ReactiveSnapshot,
    agent: &ReactiveAgent,
    expected: &ComputerState,
    command: Command,
) -> Result<ComputerState, String> {
    let current = service::load(host)?;
    let id = &agent.id;
    if !current.agents.contains(agent)
        || !gate(&current, id).works()
        || before.protocol != current.protocol
        || before
            .bruhs
            .iter()
            .find(|b| b.agent_id == *id)
            .map(|b| &b.access)
            != current
                .bruhs
                .iter()
                .find(|b| b.agent_id == *id)
                .map(|b| &b.access)
    {
        return Err("Computer access changed. Refresh Crew before continuing.".into());
    }
    service::trusted(host, id, &agent.project_path)?;
    let fresh = checked(host.computer(id, None)?, id)?;
    if fresh.session_id != expected.session_id
        || fresh.control != expected.control
        || fresh.headed != expected.headed
        || !allowed(&fresh, command)
    {
        return Err("Browser control changed. Refresh before continuing.".into());
    }
    checked(host.computer(id, Some(command))?, id)
}

impl Crew {
    pub(in crate::dock) fn reset_computer(&mut self, cx: &mut Context<Action>) {
        self.live.clear(cx);
        cx.cancel(STATUS);
        cx.cancel(POLL);
        self.computer = Computer {
            revision: self.computer.revision.wrapping_add(1),
            ..Default::default()
        };
    }

    pub(super) fn show_computer(
        &mut self,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        self.reset_computer(cx);
        self.computer_event(Event::Read(self.computer.revision), host, false, cx);
    }

    pub(super) fn computer_event(
        &mut self,
        event: Event,
        host: Arc<dyn AutomationHost>,
        writable: bool,
        cx: &mut Context<Action>,
    ) {
        if self.tab != Tab::Computer {
            return;
        }
        let Some(agent) = self.agent() else { return };
        let id = agent.id.clone();
        if !gate(&self.snapshot, &id).works() {
            return;
        }
        let computer = &self.computer;
        let revision = computer.revision;
        match event {
            Event::Live(m) => self.receive_screen(m, writable, cx),
            Event::Read(key) if key == revision && !computer.busy => {
                let next = revision.wrapping_add(1);
                cx.cancel(POLL);
                self.computer.revision = next;
                self.computer.busy = true;
                self.computer.error = None;
                cx.latest(STATUS, move || {
                    let result = host
                        .computer(&id, None)
                        .and_then(|state| checked(state, &id));
                    action(Event::Result(next, result.map(Arc::new)))
                });
            }
            Event::Change(key, request) if writable && key == revision && !computer.busy => {
                let Some(expected) = computer.state.clone().filter(|s| allowed(s, request)) else {
                    return;
                };
                let agent = agent.clone();
                let snapshot = self.snapshot.clone();
                let next = revision.wrapping_add(1);
                if cx.submit(APPLY, move || {
                    let result = change(host.as_ref(), &snapshot, &agent, &expected, request);
                    action(Event::Result(next, result.map(Arc::new)))
                }) {
                    cx.cancel(POLL);
                    self.computer.revision = next;
                    self.computer.busy = true;
                    self.computer.changing = true;
                    self.computer.error = None;
                }
            }
            Event::Result(key, result) if key == revision && computer.busy => {
                self.computer.busy = false;
                self.computer.changing = false;
                match result {
                    Err(error) => {
                        self.live.clear(cx);
                        self.computer.state = None;
                        self.computer.error = Some(error);
                    }
                    Ok(state) => {
                        let poll = !state.unsupported;
                        self.live.reconcile(host.as_ref(), Some(&state), cx);
                        self.computer.state = Some(state);
                        if poll && !self.live.streaming() {
                            cx.after(
                                POLL,
                                Duration::from_millis(COMPUTER_POLL_MS),
                                action(Event::Read(key)),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn computer_content(
        &self,
        parts: &mut Vec<View<Action>>,
        enabled: bool,
        narrow: bool,
    ) {
        let Some(agent) = self.agent() else { return };
        let gate = gate(&self.snapshot, &agent.id);
        let computer = &self.computer;
        let state = computer.state.as_deref();
        let status = if let Some(error) = &computer.error {
            error.clone()
        } else if computer.busy && state.is_none() {
            "Checking browser…".to_string()
        } else {
            computer_status_line(&gate, state)
        };
        let line_height = if status.chars().count() > if narrow { 36 } else { 68 } {
            if narrow {
                64
            } else {
                42
            }
        } else {
            22
        };
        let theme = appearance::theme();
        parts.push(
            label("crew-computer-status", status)
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: theme.secondary,
                    ..Default::default()
                })
                .height(line_height),
        );
        if !gate.works() {
            parts.push(
                row([
                    button(
                        "crew-computer-access",
                        "Access settings",
                        edit(Edit::Tab(Tab::Access)),
                    )
                    .width(154),
                    spacer(),
                ])
                .height(32),
            );
            return;
        }
        let mut actions = Vec::new();
        let mut location = self.live.navigation(enabled && !computer.changing, state);
        if let Some(state) = state {
            for (key, title, command) in [
                ("crew-computer-take", TAKE_CONTROL, Command::TakeControl),
                ("crew-computer-return", HAND_BACK, Command::HandBack),
                ("crew-computer-window", OPEN_IN_WINDOW, Command::OpenWindow),
                ("crew-computer-open", OPEN_BROWSER, Command::Open),
                ("crew-computer-close", CLOSE_BROWSER, Command::Close),
            ] {
                if allowed(state, command) {
                    actions.push(
                        button(
                            key,
                            title,
                            action(Event::Change(computer.revision, command)),
                        )
                        .control_style(appearance::outline(&theme, theme.window))
                        .width(appearance::small_action_width(title, 14) + 20)
                        .height(32)
                        .enabled(enabled && !computer.busy),
                    );
                }
            }
        }
        actions.push(
            button(
                "crew-computer-refresh",
                "Refresh",
                action(Event::Read(computer.revision)),
            )
            .control_style(appearance::outline(&theme, theme.window))
            .width(90)
            .height(32)
            .accessibility("Refresh status")
            .enabled(!computer.busy),
        );
        if narrow {
            parts.push(row(location).gap(6).height(32));
            if actions.len() > 2 {
                parts.push(row(actions.drain(..2)).gap(6).height(32));
            }
            parts.push(row(actions).gap(6).height(32));
        } else {
            location.extend(actions);
            parts.push(row(location).gap(8).height(32));
        }
    }
}
