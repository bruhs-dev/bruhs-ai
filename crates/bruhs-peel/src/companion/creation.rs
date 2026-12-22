//! Bind the first prompt to the exact thread prepared by the selected computer.
//! An interrupted reservation may be checked, but never repeated here.
use super::*;
use bruhs_models::{
    logic::app_link::{PromptPullRequest, PULL_CHECKOUT_SETUP_NOTICE},
    mobile::*,
    Uuid,
};
use commands::Outcome;
use paired::Failure;

#[derive(Clone)]
pub enum Event {
    Verify,
    Verified(Result<(), Failure>),
    Empty,
    Start,
    Reserved(Result<Outcome, Failure>),
    Check,
    OpenDraft(Arc<MobileLinkedDraft>),
    Continue(Arc<MobileLinkedDraft>, MobileLinkChoice),
    Continued(Arc<MobileLinkedDraft>, Result<Outcome, Failure>),
    Received(Result<Arc<MobileLinkedDraft>, Failure>),
    Thread(
        Arc<MobileLinkedDraft>,
        Result<Arc<MobileThreadSnapshot>, Failure>,
    ),
    Close,
}

#[derive(Default, PartialEq, Eq)]
pub(super) enum Access {
    #[default]
    Ready,
    Suspended,
    Checking,
    Retry,
}

impl Access {
    pub(super) fn view(&self) -> Option<View<Action>> {
        match self {
            Self::Ready => None,
            Self::Suspended => Some(spacer()),
            Self::Checking => Some(label("creation-check", "Checking access…")),
            Self::Retry => Some(
                column([
                    label("creation-offline", "Reconnect to continue your draft."),
                    button(
                        "retry-creation",
                        "Try again",
                        Action::Creation(Event::Verify),
                    )
                    .height(44),
                    button(
                        "disconnect",
                        "Disconnect",
                        Action::Connection(paired::Event::Disconnect),
                    )
                    .height(44),
                ])
                .padding(16),
            ),
        }
    }
}

#[derive(Default)]
pub(super) struct Opening {
    link: Option<Uuid>,
    repository: Option<String>,
    pull: Option<String>,
    computer: String,
    append: bool,
    review: Option<Arc<MobileLinkedDraft>>,
    continuing: bool,
    recovered: bool,
    empty: bool,
    interrupted: bool,
    without_project: bool,
    error: Option<&'static str>,
    retry: bool,
}

impl Opening {
    fn new(target: &MobileLinkTarget, connection: &pages::Connection) -> Self {
        let pull = target
            .pull_request
            .as_deref()
            .and_then(PromptPullRequest::parse);
        Self {
            repository: target
                .repository
                .clone()
                .or_else(|| pull.as_ref().map(|p| p.repository.slug())),
            pull: pull.map(|p| format!("{}#{}", p.repository.slug(), p.number)),
            computer: connection.host.clone(),
            ..Self::default()
        }
    }

    fn reviewing(&self, link: &Arc<MobileLinkedDraft>) -> bool {
        self.review
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, link))
    }

    pub fn view(&self) -> View<Action> {
        let mut controls = vec![heading("opening-title", "New thread").height(44)];
        if let Some(pull) = &self.pull {
            controls.push(label("pull-target", pull.as_str()).height(48));
            controls.push(label("pull-computer", self.computer.as_str()).height(44));
        }
        if let Some(link) = self.review.as_ref().filter(|_| !self.continuing) {
            let choose = |choice| Action::Creation(Event::Continue(link.clone(), choice));
            if let MobileLinkStatus::MissingRepository {
                repository,
                clone_parent,
                error,
            } = &link.state
            {
                controls.push(
                    label(
                        "progress",
                        format!("{repository} is missing from the computer."),
                    )
                    .height(58),
                );
                if let Some(path) = clone_parent {
                    controls.push(label("destination", format!("Clone into {path}?")).height(58));
                } else {
                    controls.push(
                        label(
                            "destination",
                            "Set a clone folder on the computer to clone this repository.",
                        )
                        .height(58),
                    );
                }
                if let Some(error) = error {
                    controls.push(label("clone-error", error.as_str()).height(58));
                }
                controls.push(
                    button(
                        "confirm-clone",
                        "Clone repository",
                        choose(MobileLinkChoice::Clone),
                    )
                    .enabled(clone_parent.is_some())
                    .height(44),
                );
            } else if let MobileLinkStatus::Checkout { project, error } = &link.state {
                controls.push(
                    label(
                        "progress",
                        format!("Check out the pull request in {project}?"),
                    )
                    .height(58),
                );
                controls.push(label("checkout-notice", PULL_CHECKOUT_SETUP_NOTICE).height(58));
                if let Some(error) = error {
                    controls.push(label("checkout-error", error.as_str()).height(58));
                }
                controls.push(
                    button(
                        "confirm-checkout",
                        "Check out pull request",
                        choose(MobileLinkChoice::Checkout),
                    )
                    .height(44),
                );
            } else if let MobileLinkStatus::Ready {
                without_project,
                model_fallback,
                model,
                ..
            } = &link.state
            {
                if *without_project || self.without_project {
                    controls.push(label("no-project", "This thread has no project.").height(44));
                }
                if *model_fallback {
                    controls
                        .push(label("fallback", format!("This thread uses {model}.")).height(44));
                }
                controls.push(
                    button(
                        "open-draft",
                        if self.append {
                            "Append to saved draft"
                        } else {
                            "Open draft"
                        },
                        Action::Creation(Event::OpenDraft(link.clone())),
                    )
                    .height(44),
                );
            }
            if matches!(
                link.state,
                MobileLinkStatus::Checkout { .. } | MobileLinkStatus::MissingRepository { .. }
            ) {
                controls.push(
                    button(
                        "without-project",
                        "Continue without project",
                        choose(MobileLinkChoice::WithoutProject),
                    )
                    .height(44),
                );
            }
        } else {
            controls.push(label("progress", self.error.unwrap_or("Preparing thread…")));
        }
        if self.retry {
            controls.push(
                button(
                    "check-thread",
                    "Check again",
                    Action::Creation(Event::Check),
                )
                .height(44),
            );
        }
        if !self.continuing && (self.link.is_some() || self.error.is_some()) {
            controls
                .push(button("close-progress", "Back", Action::Creation(Event::Close)).height(44));
        }
        column(controls).padding(16)
    }
}

impl Inbox {
    pub(super) fn resume_link(
        &mut self,
        cmd: &MobileCommand,
        link: Arc<MobileLinkedDraft>,
        cx: &mut Context<Action>,
    ) {
        let Some(connection) = &self.pages.connection else {
            return;
        };
        let mut opening = match &cmd.action {
            MobileAction::OpenLinkedDraft { target } => Opening::new(target, connection),
            _ => Opening::default(),
        };
        opening.link = Some(link.link_id);
        opening.recovered = true;
        self.opening = Some(opening);
        cx.emit(Action::Creation(Event::Received(Ok(link))));
    }

    pub(super) fn creation_foreground(&mut self, active: bool, cx: &mut Context<Action>) {
        if (self.pages.tab != pages::Tab::Create && self.opening.is_none())
            || self.pages.connection.is_none()
        {
            return;
        }
        if active {
            cx.emit(Action::Creation(Event::Verify));
        } else {
            cx.cancel("page");
            cx.cancel("opening");
            self.creation_access = Access::Suspended;
            if let Some(opening) = &mut self.opening {
                opening.interrupted = true;
            }
        }
    }

    pub(super) fn create(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Verify => {
                if !self.foreground
                    || !matches!(self.creation_access, Access::Retry | Access::Suspended)
                {
                    return;
                }
                let Some(connection) = &self.pages.connection else {
                    return;
                };
                let read = connection.read.clone();
                self.creation_access = Access::Checking;
                cx.latest("opening", move || {
                    let result = match read(pages::Request::CheckCreation) {
                        Ok(pages::Data::CreationAllowed) => Ok(()),
                        Ok(_) => Err(Failure::Unavailable),
                        Err(reason) => Err(reason),
                    };
                    Action::Creation(Event::Verified(result))
                });
                return;
            }
            Event::Verified(result) => {
                if !self.foreground || self.creation_access != Access::Checking {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.creation_access = Access::Ready;
                        if let Some(opening) = &self.opening {
                            if opening.link.is_some()
                                && !opening.continuing
                                && opening.error.is_none()
                            {
                                cx.emit(Action::Creation(Event::Check));
                            }
                        } else {
                            self.pages.resume_creation(cx);
                        }
                    }
                    Err(Failure::Unavailable) => self.creation_access = Access::Retry,
                    Err(reason) => cx.emit(Action::Connection(paired::Event::Failed(reason))),
                }
                return;
            }
            Event::Reserved(_) | Event::Continued(_, _) => {}
            _ if self.creation_access != Access::Ready => return,
            _ => {}
        }
        let recovering = self
            .opening
            .as_ref()
            .is_some_and(|opening| opening.recovered);
        if self.opened.is_some()
            || !(self.pages.can_send_first()
                || (recovering
                    && self.pages.allowed(MobileScope::Prompt)
                    && self.pages.can_create()))
        {
            return;
        }
        if matches!(event, Event::Start | Event::Empty) {
            let empty = matches!(event, Event::Empty);
            let ready = if empty {
                self.pages.can_create_empty()
            } else {
                self.pages.form_ready()
            };
            if !ready || self.opening.is_some() || !self.foreground || self.capture.active() {
                return;
            }
            let draft = &mut self.pages.draft;
            let Some(target) = draft.target() else {
                draft.error = Some("Check the project and model before sending.");
                return;
            };
            let text = draft.text.trim();
            if text.len() > RESPONSE_BYTES
                || (!empty
                    && target.pull_request.is_none()
                    && (text.is_empty() || text.starts_with('/')))
            {
                draft.error =
                    Some("Send plain text up to 32 KiB. Use the computer for slash commands.");
                return;
            }
            let Some(connection) = &self.pages.connection else {
                return;
            };
            let Some(submit) = connection.submit.clone() else {
                return;
            };
            let mut opening = Opening::new(&target, connection);
            opening.empty = empty;
            if cx.submit("command", move || {
                Action::Creation(Event::Reserved(submit(MobileAction::OpenLinkedDraft {
                    target,
                })))
            }) {
                self.pages.close_picker();
                self.opening = Some(opening);
            }
            return;
        }
        let Some(pending) = &mut self.opening else {
            return;
        };
        if pending.continuing && !matches!(event, Event::Continued(..)) {
            return;
        }
        match event {
            Event::Verify | Event::Verified(_) | Event::Start | Event::Empty => {}
            Event::Continue(link, choice) => {
                if !self.foreground || !pending.reviewing(&link) {
                    return;
                }
                match (&link.state, choice) {
                    (
                        MobileLinkStatus::MissingRepository {
                            clone_parent: Some(_),
                            ..
                        },
                        MobileLinkChoice::Clone,
                    ) => {}
                    (MobileLinkStatus::Checkout { .. }, MobileLinkChoice::Checkout)
                        if pending.pull.is_some() => {}
                    (
                        MobileLinkStatus::MissingRepository { .. }
                        | MobileLinkStatus::Checkout { .. },
                        MobileLinkChoice::WithoutProject,
                    ) => {}
                    _ => return,
                }
                let Some(connection) = &self.pages.connection else {
                    return;
                };
                let Some(submit) = connection.submit.clone() else {
                    return;
                };
                let read = connection.read.clone();
                pending.continuing = cx.submit("command", move || {
                    let link_id = link.link_id;
                    let result = match read(pages::Request::Link(link_id)) {
                        Ok(pages::Data::Linked(current)) if current == *link => {
                            submit(MobileAction::ContinueLinkedDraft { link_id, choice })
                        }
                        Err(error) => Err(error),
                        _ => Ok(Outcome::Rejected),
                    };
                    Action::Creation(Event::Continued(link, result))
                });
                if pending.continuing && choice == MobileLinkChoice::WithoutProject {
                    pending.without_project = true;
                }
            }
            Event::Continued(link, result) => {
                if !pending.continuing || !pending.reviewing(&link) {
                    return;
                }
                pending.continuing = false;
                pending.review = None;
                match result {
                    Ok(Outcome::Accepted) => cx.emit(Action::Creation(Event::Check)),
                    Ok(Outcome::Review) => {
                        pending.error = Some("Check delivery in the outbox before continuing.");
                        self.reload_outbox(false, cx);
                    }
                    Err(Failure::Access) => {
                        cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)))
                    }
                    _ => {
                        pending.error = Some("Couldn’t confirm repository setup. Check the computer before retrying.");
                        pending.retry = true;
                    }
                }
            }
            Event::Reserved(Ok(Outcome::Opened(id))) => {
                pending.link = Some(id);
                cx.emit(Action::Creation(Event::Check));
            }
            Event::Reserved(Ok(Outcome::Review)) => {
                pending.error = Some("Check delivery in the outbox before continuing.");
                self.reload_outbox(false, cx);
            }
            Event::Reserved(Ok(Outcome::Rejected)) => {
                pending.error = Some("The computer rejected the new thread.");
            }
            Event::Reserved(Err(Failure::Access))
            | Event::Received(Err(Failure::Access))
            | Event::Thread(_, Err(Failure::Access)) => {
                cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
            }
            Event::Reserved(_) => {
                pending.error =
                    Some("Check the computer before trying again. Delivery is uncertain.");
            }
            Event::Check => {
                let Some(id) = pending.link else { return };
                let Some(connection) = &self.pages.connection else {
                    return;
                };
                let read = connection.read.clone();
                pending.review = None;
                pending.retry = false;
                pending.error = None;
                cx.latest("opening", move || {
                    let result = match read(pages::Request::Link(id)) {
                        Ok(pages::Data::Linked(link)) if link.link_id == id => Ok(Arc::new(link)),
                        Err(e) => Err(e),
                        _ => Err(Failure::Unavailable),
                    };
                    Action::Creation(Event::Received(result))
                });
            }
            Event::OpenDraft(link) => {
                if !pending.reviewing(&link) || (!self.foreground && pending.pull.is_some()) {
                    return;
                }
                let MobileLinkStatus::Ready { thread_id, .. } = &link.state else {
                    return;
                };
                let Some(read) = self.reader.clone() else {
                    return;
                };
                let id = thread_id.clone();
                pending.review = None;
                cx.latest("opening", move || {
                    let result = read(&id, None).map(Arc::new);
                    Action::Creation(Event::Thread(link, result))
                });
            }
            Event::Received(Err(_)) | Event::Thread(_, Err(_)) => {
                pending.error = Some("Couldn’t check the new thread.");
                pending.retry = true;
            }
            Event::Received(Ok(link)) => {
                if Some(link.link_id) != pending.link {
                    return;
                }
                match &link.state {
                    MobileLinkStatus::Preparing => cx.after(
                        "opening",
                        std::time::Duration::from_millis(REFRESH_MS),
                        Action::Creation(Event::Check),
                    ),
                    MobileLinkStatus::Ready { thread_id, .. } => {
                        pending.append = !pending.recovered
                            && !self.pages.draft.text.trim().is_empty()
                            && self
                                .pages
                                .connection
                                .as_ref()
                                .and_then(|c| c.drafts.as_ref())
                                .and_then(|drafts| drafts.values.get(thread_id))
                                .is_some_and(|value| !value.is_empty());
                        pending.review = Some(link.clone());
                        if pending.pull.is_none() {
                            cx.emit(Action::Creation(Event::OpenDraft(link)));
                        }
                    }
                    MobileLinkStatus::Failed { .. } => {
                        pending.error = Some("The computer couldn’t open the new thread.")
                    }
                    MobileLinkStatus::MissingRepository { repository, .. }
                        if pending.repository.as_ref() == Some(repository) =>
                    {
                        pending.review = Some(link);
                    }
                    MobileLinkStatus::Checkout { project, .. }
                        if pending.pull.is_some() && !project.trim().is_empty() =>
                    {
                        pending.review = Some(link);
                    }
                    MobileLinkStatus::MissingRepository { .. }
                    | MobileLinkStatus::Checkout { .. } => {
                        pending.error = Some("Complete repository setup on your computer.");
                        pending.retry = true;
                    }
                }
            }
            Event::Thread(link, Ok(snapshot)) => {
                let MobileLinkStatus::Ready {
                    thread_id,
                    model,
                    model_fallback,
                    without_project,
                } = &link.state
                else {
                    return;
                };
                if Some(link.link_id) != pending.link || &snapshot.thread.id != thread_id {
                    pending.error = Some("The computer returned a different thread.");
                    return;
                }
                if pending.empty {
                    self.show_created(snapshot, cx);
                    return;
                }
                if pending.recovered {
                    self.show_created(snapshot, cx);
                    self.commands.notice =
                        Some("Thread restored. Review your message before sending.");
                    return;
                }
                if pending.pull.is_some() {
                    if self.pages.draft.text.trim().is_empty() {
                        self.show_created(snapshot, cx);
                    } else {
                        self.open_created(snapshot, false, cx);
                    }
                    return;
                }
                let selected = self.pages.draft.model.as_ref();
                let matches = selected.is_none_or(|v| v.id.is_empty() || v.id == *model);
                let confirmed = matches
                    && !pending.interrupted
                    && !model_fallback
                    && !without_project
                    && !pending.without_project
                    && snapshot.model == *model;
                self.open_created(snapshot, confirmed, cx);
            }
            Event::Close => {
                cx.cancel("opening");
                self.opening = None;
            }
        }
    }

    fn open_created(
        &mut self,
        snapshot: Arc<MobileThreadSnapshot>,
        confirmed: bool,
        cx: &mut Context<Action>,
    ) {
        let id = &snapshot.thread.id;
        let Some(drafts) = self
            .pages
            .connection
            .as_ref()
            .and_then(|c| c.drafts.as_ref())
        else {
            return;
        };
        let existing = drafts.values.get(id).map_or("", String::as_str);
        let message = self.pages.draft.text.trim();
        let text = if existing.is_empty() {
            message.to_owned()
        } else {
            format!("{existing}\n{message}")
        };
        if text.len() > RESPONSE_BYTES {
            if let Some(opening) = &mut self.opening {
                opening.error = Some(
                    "This thread already has a draft. Combining the drafts would exceed 32 KiB.",
                );
            }
            return;
        }
        let send = confirmed
            && existing.is_empty()
            && snapshot.messages.is_empty()
            && snapshot.next_before.is_none()
            && snapshot.queued_prompts == 0
            && snapshot.thread.state == MobileThreadState::Idle;
        self.show_created(snapshot, cx);
        cx.emit(Action::Draft(text));
        if send {
            cx.emit(Action::Command(commands::Command::Send));
        } else {
            self.commands.notice = Some("Review your draft before sending.");
        }
    }

    fn show_created(&mut self, snapshot: Arc<MobileThreadSnapshot>, cx: &mut Context<Action>) {
        let id = &snapshot.thread.id;
        let key = *self.keys.entry(id.clone()).or_insert_with(|| {
            let key = u64::try_from(self.threads.len()).expect("catalog size");
            self.threads.push(snapshot.thread.clone());
            key
        });
        self.opening = None;
        self.pages
            .update(pages::Event::Switch(pages::Tab::Threads), None, cx);
        self.opened = Some(key);
        self.reading = true;
        self.refresh();
        cx.emit(Action::Read(key, None, Some(snapshot)));
    }
}
