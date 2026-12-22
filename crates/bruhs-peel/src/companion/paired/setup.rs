use super::{Action, Computer, Event, Paired, Screen};
use peel::{ButtonBinding, Context, Rect, View};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
pub enum Source {
    Scan,
    Paste,
}

#[derive(Clone, Copy)]
pub enum Route {
    Direct,
    Local,
    Remote,
    Tasks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Input,
    Camera,
    Invalid,
    Unavailable,
    Rejected,
    LinkUnavailable,
    Uncertain,
    Storage,
    TaskAddress,
    TaskAccess,
    TaskStorage,
}

impl Issue {
    fn message(self) -> &'static str {
        match self {
            Self::TaskAddress => "Enter an HTTPS task host address and its access token.",
            Self::TaskAccess => "Couldn’t load tasks. Check the host address, token and connection.",
            Self::TaskStorage => "Couldn’t save this task host. Unlock your device and try again.",
            Self::Input => "Couldn’t open the pairing sheet. Try again.",
            Self::Camera => "Check camera access in Settings or paste a pairing link.",
            Self::Invalid => "Use the complete one-use pairing link shown on your computer.",
            Self::Unavailable => "Couldn’t load device trust settings. Unlock your device and try again.",
            Self::LinkUnavailable => "The link may have expired or already been used. Check that phone access is on, then get a new link from your computer.",
            Self::Rejected => "The computer rejected the link. Request a new one.",
            Self::Uncertain => "Pairing was interrupted. Check paired devices on the computer before trying again.",
            Self::Storage => "Couldn’t save the pairing. Remove this device on the computer before pairing again.",
        }
    }
}

type Confirm = Box<dyn FnOnce() -> Result<Computer, Issue> + Send>;

pub struct Offer {
    origin: String,
    pinned: bool,
    route: Route,
    confirm: Mutex<Option<Confirm>>,
    key: ButtonBinding,
}

impl Offer {
    pub fn new(
        origin: String,
        pinned: bool,
        route: Route,
        confirm: impl FnOnce() -> Result<Computer, Issue> + Send + 'static,
    ) -> Self {
        Self {
            origin,
            pinned,
            route,
            confirm: Mutex::new(Some(Box::new(confirm))),
            key: ButtonBinding::default(),
        }
    }

    fn pair(&self) -> Result<Computer, Issue> {
        let confirm = self
            .confirm
            .lock()
            .map_err(|_| Issue::Uncertain)?
            .take()
            .ok_or(Issue::Uncertain)?;
        confirm()
    }
}

pub type Pending = Box<dyn FnOnce() -> Result<Option<Offer>, Issue> + Send>;
pub(super) type ReviewLink = Box<dyn Fn(&str) -> Result<Offer, Issue>>;
pub(super) type TaskInput = Box<dyn Fn(&str) -> Result<Pending, Issue>>;
pub(super) type Present = Box<dyn Fn(Source) -> Result<Pending, Issue>>;

#[derive(Clone)]
pub enum Setup {
    Read(Source),
    ReadLinked(bruhs_models::Uuid, Source),
    TaskHost,
    Address(String),
    EnterToken,
    Reviewed(Result<Option<Arc<Offer>>, Issue>),
    Advanced,
    Incoming(Result<Arc<Offer>, Issue>),
    ConfirmLink(ButtonBinding),
    Finished(Result<Computer, Issue>),
    Back,
}

pub(super) enum Page {
    Intro,
    Reading,
    TaskToken(String),
    Advanced,
    TaskAddress(String),
    Review(Arc<Offer>),
    Pairing,
    Incoming(Arc<Offer>),
    Saved,
    Error(Issue),
}

impl Paired {
    /// Opt in to device pairing. Merely displaying setup reads neither the
    /// clipboard nor the saved computer catalog.
    pub fn with_pairing(
        mut self,
        present: impl Fn(Source) -> Result<Pending, Issue> + 'static,
    ) -> Self {
        self.present = Some(Box::new(present));
        self.screen = Screen::Setup(Page::Intro);
        self
    }

    pub fn with_task_host(
        mut self,
        present: impl Fn(&str) -> Result<Pending, Issue> + 'static,
    ) -> Self {
        self.task_input = Some(Box::new(present));
        self
    }

    pub fn with_pairing_links(
        mut self,
        review: impl Fn(&str) -> Result<Offer, Issue> + 'static,
    ) -> Self {
        self.review_link = Some(Box::new(review));
        self
    }

    pub(super) fn can_review_link(&self) -> bool {
        self.incoming.is_none()
            && self.review_link.is_some()
            && match &self.screen {
                Screen::Setup(
                    Page::Reading | Page::TaskToken(_) | Page::Review(_) | Page::Pairing,
                ) => false,
                Screen::Tasks(board) => !board.busy(),
                Screen::Management(_) | Screen::Relay(_) => false,
                Screen::Open(inbox) => {
                    !inbox.commands.busy() && !inbox.capture.active() && inbox.opening.is_none()
                }
                _ => true,
            }
    }

    pub(super) fn show_link(&mut self, offer: Result<Arc<Offer>, Issue>, cx: &mut Context<Action>) {
        if !self.can_review_link() {
            return;
        }
        self.pause_connect(cx);
        if matches!(self.screen, Screen::Loading) {
            self.reset(cx);
        }
        if let Screen::Open(inbox) = &mut self.screen {
            inbox.set_foreground(false, cx);
        }
        if let Screen::Tasks(board) = &mut self.screen {
            board.activate(false, cx);
        }
        self.incoming = Some(match offer {
            Ok(offer) => Page::Incoming(offer),
            Err(issue) => Page::Error(issue),
        });
    }

    pub(super) fn incoming_action(&mut self, event: Setup, cx: &mut Context<Action>) {
        match (&self.incoming, event) {
            (Some(Page::Incoming(offer)), Setup::ConfirmLink(key))
                if self.foreground && offer.key == key =>
            {
                let offer = Arc::clone(offer);
                if cx.submit("pairing", move || {
                    Action::Connection(Event::Setup(Setup::Finished(offer.pair())))
                }) {
                    self.incoming = Some(Page::Pairing);
                }
            }
            (Some(Page::Pairing), Setup::Finished(result)) => {
                self.incoming = Some(match result {
                    Ok(_) => Page::Saved,
                    Err(issue) => Page::Error(issue),
                });
            }
            (Some(Page::Incoming(_) | Page::Saved | Page::Error(_)), Setup::Back) => {
                self.incoming = None;
                if let Screen::Tasks(board) = &mut self.screen {
                    board.activate(self.foreground, cx);
                }
                if let Screen::Open(inbox) = &mut self.screen {
                    inbox.set_foreground(self.foreground, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn setup_action(&mut self, event: Setup, cx: &mut Context<Action>) {
        let Some(present) = self.present.as_ref() else {
            return;
        };
        let Screen::Setup(page) = &self.screen else {
            return;
        };
        let next = match (page, event) {
            (Page::Intro, Setup::Advanced) if self.link.is_none() => Page::Advanced,
            (Page::Intro, Setup::ReadLinked(key, source))
                if self.foreground
                    && self.link.as_ref().is_some_and(|review| review.key() == key) =>
            {
                Self::read_input(present(source), Page::Reading, cx)
            }
            (Page::Intro | Page::Advanced, Setup::Read(source))
                if self.foreground && self.link.is_none() =>
            {
                Self::read_input(present(source), Page::Reading, cx)
            }
            (Page::Advanced, Setup::TaskHost) if self.task_input.is_some() => {
                Page::TaskAddress(String::new())
            }
            (Page::TaskAddress(_), Setup::Back) => Page::Advanced,
            (Page::TaskAddress(_), Setup::Address(address)) => Page::TaskAddress(address),
            (Page::TaskAddress(address), Setup::EnterToken)
                if self.foreground && !address.trim().is_empty() =>
            {
                let Some(input) = &self.task_input else {
                    return;
                };
                Self::read_input(input(address), Page::TaskToken(address.clone()), cx)
            }
            (Page::Reading, Setup::Reviewed(Ok(Some(offer))))
                if self.link.is_some() && matches!(offer.route, Route::Tasks) =>
            {
                Page::Error(Issue::Invalid)
            }
            (Page::TaskToken(address), Setup::Reviewed(Ok(None)) | Setup::Back) => {
                cx.cancel("pairing-input");
                Page::TaskAddress(address.clone())
            }
            (Page::Reading | Page::TaskToken(_), Setup::Reviewed(Ok(Some(offer)))) => {
                Page::Review(offer)
            }
            (Page::Reading, Setup::Reviewed(Ok(None))) => Page::Intro,
            (Page::Reading | Page::TaskToken(_), Setup::Reviewed(Err(issue)))
            | (Page::Pairing, Setup::Finished(Err(issue))) => Page::Error(issue),
            (Page::Review(offer), Setup::ConfirmLink(key))
                if self.foreground && offer.key == key =>
            {
                let offer = Arc::clone(offer);
                if !cx.submit("pairing", move || {
                    Action::Connection(Event::Setup(Setup::Finished(offer.pair())))
                }) {
                    return;
                }
                Page::Pairing
            }
            (Page::Pairing, Setup::Finished(Ok(host))) => {
                if self.link.is_some() && host.task {
                    self.clear_link(cx);
                    self.screen = Screen::Setup(Page::Error(Issue::Rejected));
                    return;
                }
                self.select(&host, cx);
                return;
            }
            (Page::Pairing, _) => return,
            (_, Setup::Back) => {
                cx.cancel("pairing-input");
                Page::Intro
            }
            _ => return,
        };
        self.screen = Screen::Setup(next);
    }

    fn read_input(result: Result<Pending, Issue>, waiting: Page, cx: &mut Context<Action>) -> Page {
        match result {
            Ok(wait) => {
                cx.latest("pairing-input", move || {
                    Action::Connection(Event::Setup(Setup::Reviewed(
                        wait().map(|p| p.map(Arc::new)),
                    )))
                });
                waiting
            }
            Err(issue) => Page::Error(issue),
        }
    }

    pub(super) fn setup_view(&self, page: &Page, bounds: Rect) -> View<Action> {
        self.setup_view_at_scale(page, bounds, crate::companion::phone::text_scale())
    }

    pub(super) fn setup_view_at_scale(
        &self,
        page: &Page,
        bounds: Rect,
        scale: f64,
    ) -> View<Action> {
        layout::screen(
            page,
            self.mode,
            bounds,
            self.task_input.is_some(),
            self.relay.is_some(),
            self.link.as_deref(),
            scale,
        )
    }
}

pub(super) mod layout;
