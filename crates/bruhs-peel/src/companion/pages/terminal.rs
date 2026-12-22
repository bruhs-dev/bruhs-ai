use super::*;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    task::Poll,
};

pub type Watch = Arc<dyn Fn() -> Box<dyn Feed> + Send + Sync>;

pub trait Feed {
    /// Active controller identity for the latest screen. Observers never expose a session.
    fn session(&self) -> Option<bruhs_models::Uuid> {
        None
    }

    fn poll_frame(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Result<Option<String>, Failure>>;
}

use crate::companion::{
    commands::{Outcome, Submit},
    paired, Inbox,
};
use std::{cell::RefCell, future::poll_fn, rc::Rc};

const STREAM: Key = "watch-terminal";

#[derive(Clone)]
pub enum Edit {
    Open,
    Frame(Arc<()>, Result<Option<String>, Failure>),
    Draft(String),
    Press(Press),
    Submitted(Arc<()>, Result<Outcome, Failure>),
}

#[derive(Clone)]
pub struct Press {
    generation: u64,
    key: Option<TerminalInput>,
}

struct Controller {
    session: Uuid,
    generation: u64,
    submit: Submit,
    draft: String,
}

impl Controller {
    fn generation() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    fn controls(&self, busy: bool, views: &mut Vec<View<Action>>) {
        use TerminalInput as Input;
        let control = |id, label: &'static str, key| {
            button(
                id,
                label,
                Action::Terminal(Edit::Press(Press {
                    generation: self.generation,
                    key,
                })),
            )
            .enabled(!busy)
            .height(44)
        };
        let field = if busy {
            label("terminal-busy", "Sending input…")
        } else {
            editor(
                "terminal-input",
                "Terminal input",
                self.generation,
                &self.draft,
                |value| Action::Terminal(Edit::Draft(value)),
            )
        };
        views.push(
            row([
                field.height(44),
                control("terminal-send", "Send text", None).width(98),
            ])
            .height(44),
        );
        views.push(
            row([
                control("terminal-enter", "Enter", Some(Input::Enter)),
                control("terminal-tab", "Tab", Some(Input::Tab)),
                control("terminal-backspace", "Backspace", Some(Input::Backspace)).width(112),
                control("terminal-escape", "Esc", Some(Input::Escape)),
            ])
            .height(44)
            .gap(4),
        );
        views.push(
            row([
                control("terminal-interrupt", "Ctrl+C", Some(Input::Interrupt)).width(74),
                control("terminal-left", "Left", Some(Input::Left)),
                control("terminal-up", "Up", Some(Input::Up)),
                control("terminal-down", "Down", Some(Input::Down)),
                control("terminal-right", "Right", Some(Input::Right)),
            ])
            .height(44)
            .gap(4),
        );
    }
}

pub(crate) struct Viewer {
    owner: Arc<()>,
    feed: Option<Rc<RefCell<Box<dyn Feed>>>>,
    screen: Option<TextSnapshot>,
    device: Uuid,
    controller: Option<Controller>,
    notice: Option<&'static str>,
}

impl Viewer {
    fn session(&self) -> Option<Uuid> {
        self.feed
            .as_ref()?
            .borrow()
            .session()
            .filter(|id| !id.is_nil())
    }

    fn bind(&mut self, submit: Option<Submit>) {
        let Some((session, submit)) = self.session().zip(submit) else {
            self.controller = None;
            return;
        };
        if !self
            .controller
            .as_ref()
            .is_some_and(|c| c.session == session && Arc::ptr_eq(&c.submit, &submit))
        {
            self.controller = Some(Controller {
                session,
                generation: Controller::generation(),
                draft: String::new(),
                submit,
            });
        }
    }

    fn listen(&self, cx: &mut Context<Action>) {
        let Some(feed) = self.feed.clone() else {
            return;
        };
        let owner = self.owner.clone();
        cx.local(STREAM, async move {
            let frame = poll_fn(|cx| feed.borrow_mut().poll_frame(cx)).await;
            Action::Terminal(Edit::Frame(owner, frame))
        });
    }
}

impl Connection {
    fn terminal_submit(&self) -> Option<&Submit> {
        if !self.device.scopes.contains(&MobileScope::TerminalInput) {
            return None;
        }
        self.submit.as_ref()
    }
}

impl Inbox {
    pub(crate) fn offers_terminal(&self) -> bool {
        self.pages.connection.as_ref().is_some_and(|c| {
            c.terminal.is_some()
                && !c.device.revoked
                && c.device.expires_at_ms > bruhs_models::EpochMs::now().as_millis()
                && c.device.scopes.contains(&MobileScope::Read)
                && c.device.scopes.contains(&MobileScope::Terminal)
        }) && self.outbox.as_ref().is_none_or(|q| !q.offline)
    }

    pub(crate) fn terminal_in_options(&self) -> bool {
        self.pages.allowed(MobileScope::Prompt)
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.saved.is_some() && c.drafts.is_some())
            && matches!(self.history, Some(crate::companion::History::Ready(_)))
    }

    pub(crate) fn terminal_button(&self) -> View<Action> {
        button(
            "view-terminal",
            "View active terminal",
            Action::Terminal(Edit::Open),
        )
        .height(44)
        .enabled(!self.commands.busy())
    }

    pub(crate) fn cancel_terminal(&mut self, cx: &mut Context<Action>) {
        cx.cancel(STREAM);
        self.terminal = None;
    }

    fn terminal_connection(&self) -> Option<&Connection> {
        let viewer = self.terminal.as_ref()?;
        let connection = self.pages.connection.as_ref()?;
        (self.foreground && self.offers_terminal() && viewer.device == connection.device.id)
            .then_some(connection)
    }

    fn controller(&self) -> Option<&Controller> {
        let viewer = self.terminal.as_ref()?;
        let controller = viewer.controller.as_ref()?;
        (viewer.session()? == controller.session
            && Arc::ptr_eq(
                self.terminal_connection()?.terminal_submit()?,
                &controller.submit,
            ))
        .then_some(controller)
    }

    fn terminal_input(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if self.terminal.is_none() || self.commands.busy() {
            return;
        }
        if self.controller().is_none() {
            if self.terminal_connection().is_none() {
                self.cancel_terminal(cx);
                cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
            } else if let Some(viewer) = self.terminal.as_mut() {
                viewer.controller = None;
            }
            return;
        }
        let Some(viewer) = self.terminal.as_mut() else {
            return;
        };
        let Some(controller) = viewer.controller.as_mut() else {
            return;
        };
        let input = match edit {
            Edit::Draft(value) => {
                controller.draft = value;
                return;
            }
            Edit::Press(press) if press.generation == controller.generation => press
                .key
                .unwrap_or_else(|| TerminalInput::Text(controller.draft.clone())),
            _ => return,
        };
        if !input.valid() {
            viewer.notice = Some("Enter up to 4096 bytes without control characters.");
            return;
        }
        let token = Arc::new(());
        let ticket = token.clone();
        let submit = controller.submit.clone();
        let session = controller.session;
        if cx.submit("terminal-input", move || {
            let result = submit(MobileAction::TerminalInput { session, input });
            Action::Terminal(Edit::Submitted(ticket, result))
        }) {
            self.commands.terminal = Some(token);
            controller.draft.clear();
            controller.generation = Controller::generation();
            viewer.notice = None;
        } else {
            viewer.notice = Some("Another terminal request is still pending.");
        }
    }

    pub(crate) fn terminal_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        match event {
            Edit::Draft(_) | Edit::Press(_) => self.terminal_input(event, cx),
            Edit::Submitted(ticket, result) => {
                if !self
                    .commands
                    .terminal
                    .as_ref()
                    .is_some_and(|pending| Arc::ptr_eq(pending, &ticket))
                {
                    return;
                }
                self.commands.terminal = None;
                let notice = match result {
                    Ok(Outcome::Accepted) => return,
                    Ok(Outcome::Rejected) => "The computer rejected terminal input.",
                    Err(reason @ (Failure::Access | Failure::Storage)) => {
                        self.cancel_terminal(cx);
                        cx.emit(Action::Connection(paired::Event::Failed(reason)));
                        return;
                    }
                    Ok(Outcome::Review | Outcome::Opened(_)) | Err(Failure::Unavailable) => {
                        "Delivery uncertain. Check the terminal before sending again."
                    }
                };
                if let Some(viewer) = self.terminal.as_mut() {
                    viewer.notice = Some(notice);
                } else {
                    self.commands.notice = Some(notice);
                }
            }
            Edit::Open => {
                if !self.foreground
                    || !self.offers_terminal()
                    || self.opened().is_none()
                    || self.commands.busy()
                    || self.terminal.as_ref().is_some_and(|t| t.feed.is_some())
                {
                    return;
                }
                let Some((device, watch)) = self
                    .pages
                    .connection
                    .as_ref()
                    .and_then(|c| c.terminal.clone().map(|watch| (c.device.id, watch)))
                else {
                    return;
                };
                self.prompts = Default::default();
                self.stop_follow(cx);
                self.stop_media(cx);
                let viewer = Viewer {
                    owner: Arc::new(()),
                    feed: Some(Rc::new(RefCell::new(watch()))),
                    screen: None,
                    device,
                    controller: None,
                    notice: None,
                };
                viewer.listen(cx);
                self.terminal = Some(viewer);
                cx.focus("terminal-back");
            }
            Edit::Frame(owner, result) => {
                let connection = self.terminal_connection();
                let allowed = connection.is_some();
                let submit = connection.and_then(Connection::terminal_submit).cloned();
                let Some(viewer) = self
                    .terminal
                    .as_mut()
                    .filter(|t| t.feed.is_some() && Arc::ptr_eq(&owner, &t.owner))
                else {
                    return;
                };
                match if allowed {
                    result
                } else {
                    Err(Failure::Access)
                } {
                    Ok(frame) if frame.as_ref().is_none_or(|s| s.len() <= RESPONSE_BYTES) => {
                        viewer.bind(submit.filter(|_| frame.is_some()));
                        let mut text = TextBuffer::default();
                        let value = frame
                            .as_deref()
                            .unwrap_or("No active terminal fits the mobile screen limit.");
                        let style = crate::appearance::prose_for(self.mode);
                        text.push_styled(
                            value,
                            TextStyle {
                                font: style.code,
                                size: 13,
                                ..style.body
                            },
                        );
                        viewer.screen = Some(text.snapshot());
                        viewer.listen(cx);
                    }
                    Err(reason @ (Failure::Access | Failure::Storage)) => {
                        self.cancel_terminal(cx);
                        cx.emit(Action::Connection(paired::Event::Failed(reason)));
                    }
                    _ => {
                        viewer.controller = None;
                        viewer.screen = None;
                        viewer.feed = None;
                    }
                }
            }
        }
    }

    pub(crate) fn terminal_view(&self) -> Option<View<Action>> {
        let viewer = self.terminal.as_ref()?;
        let controller = self.controller();
        let mut views = vec![row([
            button("terminal-back", "Back", Action::Back).width(72),
            heading(
                "terminal-title",
                if controller.is_some() {
                    "Terminal control"
                } else {
                    "Terminal (read only)"
                },
            ),
        ])
        .height(44)
        .center_items()];
        if let Some(text) = &viewer.screen {
            views.push(document("terminal-screen", "Terminal output", text.clone()));
        } else if viewer.feed.is_some() {
            views.push(label("terminal-connecting", "Connecting…"));
        } else {
            views.push(label("terminal-disconnected", "Terminal disconnected."));
            views.push(
                button("terminal-retry", "Reconnect", Action::Terminal(Edit::Open))
                    .height(44)
                    .enabled(!self.commands.busy()),
            );
        }
        if let Some(notice) = viewer.notice {
            views.push(label("terminal-notice", notice).height(48));
        }
        if let Some(controller) = controller {
            controller.controls(self.commands.busy(), &mut views);
        }
        Some(column(views).gap(8).padding(12))
    }
}
