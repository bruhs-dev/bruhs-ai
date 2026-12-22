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
    Saved(Arc<FirstDraft>, Result<(), Failure>),
    Close,
}

pub struct FirstDraft {
    snapshot: Arc<MobileThreadSnapshot>,
    text: String,
    send: bool,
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
    pub(super) external: Option<Arc<paired::DraftOffer>>,
    link: Option<Uuid>,
    repository: Option<String>,
    pull: Option<String>,
    computer: String,
    append: bool,
    review: Option<Arc<MobileLinkedDraft>>,
    continuing: bool,
    saving: Option<Arc<FirstDraft>>,
    saved_for: Option<String>,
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

    pub fn view(&self, bounds: Rect, mode: ThemeMode) -> View<Action> {
        let progress =
            cfg!(any(test, target_os = "ios")) && self.review.is_none() && self.pull.is_none();
        let theme = crate::appearance::theme_for(mode);
        let title = heading("opening-title", "New thread");
        let title = if progress {
            let size = phone::display(18).min(32);
            title
                .height((size + 16).max(44))
                .control_style(ControlStyle {
                    text: TextStyle {
                        size,
                        ..theme.heading
                    },
                    ..Default::default()
                })
        } else {
            title.height(44)
        };
        let command = |key, name: &'static str, action| {
            let button = button(key, name, action);
            if !progress {
                return button.height(44);
            }
            let mut style = crate::appearance::outline(&theme, theme.window);
            style.text.size = phone::display(14).min(28);
            button
                .height((style.text.size + 20).max(44))
                .control_style(style)
        };
        let mut controls = vec![title];
        if let Some(pull) = &self.pull {
            controls.push(label("pull-target", pull.as_str()).height(48));
            controls.push(label("pull-computer", self.computer.as_str()).height(44));
        }
        self.controls(
            &mut controls,
            |key, text| {
                if progress && key == "progress" {
                    return conversation::phone_notice(
                        mode,
                        ("reservation-state", key),
                        text,
                        self.error.is_some(),
                        Rect {
                            width: bounds.width - 32.,
                            ..bounds
                        },
                    );
                }
                let caption = label(key, text);
                match key {
                    "progress" if self.review.is_none() || self.continuing => caption,
                    "no-project" | "fallback" => caption.height(44),
                    _ => caption.height(58),
                }
            },
            command,
        );
        if self.can_close() {
            controls.push(command(
                "close-progress",
                "Back",
                Action::Creation(Event::Close),
            ));
        }
        let panel = column(controls).padding(16);
        if progress {
            panel
                .scroll_y_fit("reservation-progress")
                .scroll_label("New thread")
        } else {
            panel
        }
    }

    pub(super) fn can_close(&self) -> bool {
        !self.continuing && self.saving.is_none() && (self.link.is_some() || self.error.is_some())
    }

    pub(super) fn controls(
        &self,
        controls: &mut Vec<View<Action>>,
        message: impl Fn(peel::Key, &str) -> View<Action>,
        button: impl Fn(peel::Key, &'static str, Action) -> View<Action>,
    ) {
        if let Some(link) = self.review.as_ref().filter(|_| !self.continuing) {
            let choose = |choice| Action::Creation(Event::Continue(link.clone(), choice));
            if let MobileLinkStatus::MissingRepository {
                repository,
                clone_parent,
                error,
            } = &link.state
            {
                controls.push(message(
                    "progress",
                    &format!("{repository} is missing from the computer."),
                ));
                if let Some(path) = clone_parent {
                    controls.push(message("destination", &format!("Clone into {path}?")));
                } else {
                    controls.push(message(
                        "destination",
                        "Set a clone folder on the computer to clone this repository.",
                    ));
                }
                if let Some(error) = error {
                    controls.push(message("clone-error", error.as_str()));
                }
                controls.push(
                    button(
                        "confirm-clone",
                        "Clone repository",
                        choose(MobileLinkChoice::Clone),
                    )
                    .enabled(clone_parent.is_some()),
                );
            } else if let MobileLinkStatus::Checkout { project, error } = &link.state {
                controls.push(message(
                    "progress",
                    &format!("Check out the pull request in {project}?"),
                ));
                controls.push(message("checkout-notice", PULL_CHECKOUT_SETUP_NOTICE));
                if let Some(error) = error {
                    controls.push(message("checkout-error", error.as_str()));
                }
                controls.push(button(
                    "confirm-checkout",
                    "Check out pull request",
                    choose(MobileLinkChoice::Checkout),
                ));
            } else if let MobileLinkStatus::Ready {
                without_project,
                model_fallback,
                model,
                ..
            } = &link.state
            {
                if *without_project || self.without_project {
                    controls.push(message("no-project", "This thread has no project."));
                }
                if *model_fallback {
                    controls.push(message("fallback", &format!("This thread uses {model}.")));
                }
                controls.push(button(
                    "open-draft",
                    if self.append {
                        "Append to saved draft"
                    } else {
                        "Open draft"
                    },
                    Action::Creation(Event::OpenDraft(link.clone())),
                ));
            }
            if matches!(
                link.state,
                MobileLinkStatus::Checkout { .. } | MobileLinkStatus::MissingRepository { .. }
            ) {
                controls.push(button(
                    "without-project",
                    "Continue without project",
                    choose(MobileLinkChoice::WithoutProject),
                ));
            }
        } else {
            controls.push(message(
                "progress",
                if self.saving.is_some() {
                    "Saving draft…"
                } else {
                    self.error.unwrap_or("Preparing thread…")
                },
            ));
        }
        if self.retry {
            controls.push(button(
                "check-thread",
                "Check again",
                Action::Creation(Event::Check),
            ));
        }
    }
}

impl Inbox {
    fn reserve(
        &mut self,
        target: MobileLinkTarget,
        opening: Opening,
        cx: &mut Context<Action>,
    ) -> bool {
        let Some(submit) = self
            .pages
            .connection
            .as_ref()
            .and_then(|c| c.submit.clone())
        else {
            return false;
        };
        if !cx.submit("command", move || {
            Action::Creation(Event::Reserved(submit(MobileAction::OpenLinkedDraft {
                target,
            })))
        }) {
            return false;
        }
        self.pages.close_picker();
        self.opening = Some(opening);
        true
    }

    pub(super) fn prepare_link(
        &mut self,
        offer: Arc<paired::DraftOffer>,
        target: MobileLinkTarget,
        cx: &mut Context<Action>,
    ) -> bool {
        let Some(connection) = self.pages.connection.as_ref() else {
            return false;
        };
        let mut opening = Opening::new(&target, connection);
        opening.external = Some(offer);
        if !self.reserve(target, opening, cx) {
            return false;
        }
        self.close(cx);
        true
    }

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
                                && opening.saving.is_none()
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
            Event::Saved(draft, result) => {
                self.saved_first_draft(draft, result, cx);
                return;
            }
            Event::Reserved(_) | Event::Continued(_, _) => {}
            _ if self.creation_access != Access::Ready => return,
            _ => {}
        }
        let external = self.opening.as_ref().is_some_and(|o| o.external.is_some());
        if external && matches!(event, Event::Thread(..) | Event::OpenDraft(_)) {
            return;
        }
        let recovering = external
            || self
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
            let mut opening = Opening::new(&target, connection);
            opening.empty = empty;
            self.reserve(target, opening, cx);
            return;
        }
        let Some(pending) = &mut self.opening else {
            return;
        };
        if pending.saving.is_some() || pending.continuing && !matches!(event, Event::Continued(..))
        {
            return;
        }
        match event {
            Event::Verify | Event::Verified(_) | Event::Saved(..) | Event::Start | Event::Empty => {
            }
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
                if let Some(saved) = &pending.saved_for {
                    if !matches!(&link.state, MobileLinkStatus::Ready{thread_id,..} if thread_id == saved)
                    {
                        pending.error = Some("The computer returned a different thread.");
                        return;
                    }
                }
                match &link.state {
                    MobileLinkStatus::Preparing => cx.after(
                        "opening",
                        std::time::Duration::from_millis(REFRESH_MS),
                        Action::Creation(Event::Check),
                    ),
                    MobileLinkStatus::Ready { thread_id, .. } => {
                        if let Some(offer) = pending.external.take() {
                            self.opening = None;
                            cx.emit(offer.prepared(link));
                            return;
                        }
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
                if external && !pending.can_close() {
                    return;
                }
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
        if let Some(write) = self.save_link.clone() {
            let expected = existing.to_owned();
            let draft = Arc::new(FirstDraft {
                snapshot,
                text,
                send,
            });
            let ticket = draft.clone();
            let opening = self.opening.as_mut().expect("active reservation");
            if cx.submit("linked-save", move || {
                let result = write(&ticket.snapshot.thread.id, &expected, &ticket.text);
                Action::Creation(Event::Saved(ticket, result))
            }) {
                opening.saving = Some(draft);
            } else {
                opening.error = Some("Another draft is being saved. Try again.");
            }
            return;
        }
        self.show_created(snapshot, cx);
        cx.emit(Action::Draft(text));
        self.finish_first_prompt(send, cx);
    }

    fn saved_first_draft(
        &mut self,
        draft: Arc<FirstDraft>,
        result: Result<(), Failure>,
        cx: &mut Context<Action>,
    ) {
        let Some(opening) = self.opening.as_mut().filter(|opening| {
            opening
                .saving
                .as_ref()
                .is_some_and(|pending| Arc::ptr_eq(pending, &draft))
        }) else {
            return;
        };
        opening.saving = None;
        if matches!(result, Err(Failure::Access))
            || self.opened.is_some()
            || !self.pages.can_send_first()
        {
            cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
            return;
        }
        if result.is_err() {
            opening.error = Some("Couldn’t update the saved draft. Check it before trying again.");
            return;
        }
        let Some(connection) = self.pages.connection.as_mut() else {
            return;
        };
        if connection.device.revoked
            || connection.device.expires_at_ms <= bruhs_models::EpochMs::now().as_millis()
        {
            cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
            return;
        }
        let Some(drafts) = connection.drafts.as_mut() else {
            return;
        };
        let id = draft.snapshot.thread.id.clone();
        drafts.values.insert(id.clone(), draft.text.clone());
        if opening.interrupted || !self.foreground || self.creation_access != Access::Ready {
            opening.saved_for = Some(id);
            opening.recovered = true;
            if self.foreground && self.creation_access == Access::Ready {
                cx.emit(Action::Creation(Event::Check));
            }
            return;
        }
        self.show_created(draft.snapshot.clone(), cx);
        self.finish_first_prompt(draft.send, cx);
    }

    fn finish_first_prompt(&mut self, send: bool, cx: &mut Context<Action>) {
        if send {
            cx.emit(Action::Command(commands::Command::Send));
        } else {
            self.commands.notice = Some("Review your draft before sending.");
        }
    }

    pub(super) fn include_thread(&mut self, thread: &MobileThread) -> u64 {
        *self.keys.entry(thread.id.clone()).or_insert_with(|| {
            let key = u64::try_from(self.threads.len()).expect("catalog size");
            self.threads.push(thread.clone());
            key
        })
    }

    fn show_created(&mut self, snapshot: Arc<MobileThreadSnapshot>, cx: &mut Context<Action>) {
        let key = self.include_thread(&snapshot.thread);
        self.opening = None;
        self.pages
            .update(pages::Event::Switch(pages::Tab::Threads), None, cx);
        self.opened = Some(key);
        self.reading = true;
        self.refresh();
        cx.emit(Action::Read(key, None, Some(snapshot)));
    }
}
