use super::*;
use crate::companion::pages::{Data, Request, Tab};
use bruhs_models::{
    logic::app_link::{
        parse_prompt_link, LinkedPrompt, PromptDestination, PromptLink, PromptLinkError,
    },
    mobile::{MobileLinkStatus, MobileLinkTarget, MobileLinkedDraft, MobileScope, RESPONSE_BYTES},
    EpochMs, Uuid,
};

mod view;

pub type SaveLink = Arc<dyn Fn(&str, &str, &str) -> Result<(), Failure> + Send + Sync>;

#[derive(Clone)]
pub struct Offer {
    key: Uuid,
    epoch: u64,
    route: Route,
    prompt: Option<LinkedPrompt>,
}

#[derive(Clone)]
enum Route {
    Existing(String),
    Create(MobileLinkTarget),
    Prepared(MobileLinkTarget, Arc<MobileLinkedDraft>),
}

#[derive(Clone)]
pub enum Link {
    Review(Arc<Offer>),
    Invalid(PromptLinkError),
    DismissError,
    Pair(Uuid),
    ChooseAnother(Uuid),
    Prepare(Uuid),
    Open(Uuid),
    Dismiss(Uuid),
    Loaded(Uuid, Result<Arc<MobileThreadSnapshot>, Failure>),
    Saved(Uuid, Result<(Arc<MobileThreadSnapshot>, String), Failure>),
}

fn action(event: Link) -> Action {
    Action::Connection(Event::Linked(event))
}

#[derive(PartialEq)]
enum Phase {
    Ready,
    Reading,
    Saving,
    RefreshAfterSave,
}

pub(super) struct Review {
    offer: Arc<Offer>,
    expected: String,
    from_chooser: bool,
    phase: Phase,
    error: Option<&'static str>,
}

impl Review {
    pub(super) fn new(offer: Arc<Offer>) -> Self {
        Self {
            offer,
            expected: String::new(),
            from_chooser: false,
            phase: Phase::Ready,
            error: None,
        }
    }
    pub(super) fn can_choose(&self, hosts: &[Computer]) -> bool {
        self.offer.can_choose(hosts)
    }

    pub(super) fn can_pair(&self) -> bool {
        self.offer.can_pair()
    }

    pub(super) fn back(&self) -> Option<Action> {
        self.from_chooser
            .then(|| action(Link::ChooseAnother(self.key())))
    }

    pub(super) fn key(&self) -> Uuid {
        self.offer.key
    }

    pub(super) fn dismiss(&self) -> Event {
        Event::Linked(Link::Dismiss(self.offer.key))
    }

    pub(super) fn saving(&self) -> bool {
        matches!(self.phase, Phase::Saving | Phase::RefreshAfterSave)
    }
}

impl Offer {
    fn parse(url: &str, epoch: u64, parsed: PromptLink) -> Option<Self> {
        if parsed.prompt.is_none()
            && !matches!(parsed.destination, PromptDestination::PullRequest(_))
        {
            return None;
        }
        let prompt = parsed.prompt;
        let encoded = url.split_once('?')?.1;
        if encoded.contains('#')
            || prompt.as_ref().is_some_and(|p| p.text.contains('\u{fffd}'))
            || encoded.split('%').skip(1).any(|s| {
                s.as_bytes()
                    .get(..2)
                    .is_none_or(|bytes| !bytes.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return None;
        }
        let mut target = MobileLinkTarget {
            project_id: None,
            repository: None,
            provider: None,
            model: None,
            pull_request: None,
        };
        let route = match parsed.destination {
            PromptDestination::Thread(thread) => Route::Existing(thread),
            PromptDestination::New { repository, model } => {
                target.repository = repository.map(|repo| repo.slug());
                if let Some(model) = model {
                    if model
                        .id
                        .as_deref()
                        .is_some_and(|id| id.contains('\u{fffd}'))
                    {
                        return None;
                    }
                    target.provider = model.provider;
                    target.model = model.id;
                }
                Route::Create(target)
            }
            PromptDestination::PullRequest(pr) => {
                target.pull_request = Some(format!("{}#{}", pr.repository.slug(), pr.number));
                Route::Create(target)
            }
        };
        for field in encoded.split('&') {
            let (key, value) = field.split_once('=')?;
            let present = match (key, &route) {
                ("prompt", _) => prompt.is_some(),
                ("repo", Route::Create(t)) => t.repository.is_some(),
                ("model", Route::Create(t)) => t.model.is_some(),
                ("provider", Route::Create(t)) => t.provider.is_some(),
                ("pr", Route::Create(t)) => t.pull_request.is_some(),
                _ => false,
            };
            if value.is_empty() || !present {
                return None;
            }
        }
        Some(Self {
            key: Uuid::new_v4(),
            epoch,
            route,
            prompt,
        })
    }

    fn can_pair(&self) -> bool {
        matches!(self.route, Route::Create(_))
    }

    fn can_choose(&self, hosts: &[Computer]) -> bool {
        self.can_pair() && hosts.iter().any(|h| !h.task)
    }

    fn thread(&self) -> Option<&str> {
        match &self.route {
            Route::Existing(id) => Some(id),
            Route::Prepared(_, link) => match &link.state {
                MobileLinkStatus::Ready { thread_id, .. } => Some(thread_id),
                _ => None,
            },
            Route::Create(_) => None,
        }
    }

    pub(in crate::companion) fn prepared(&self, link: Arc<MobileLinkedDraft>) -> Action {
        let Route::Create(target) = &self.route else {
            return Action::Connection(Event::Failed(Failure::Access));
        };
        action(Link::Review(Arc::new(Self {
            key: Uuid::new_v4(),
            epoch: self.epoch,
            route: Route::Prepared(target.clone(), link),
            prompt: self.prompt.clone(),
        })))
    }

    fn destination<'a>(&self, inbox: &'a Inbox) -> Option<&'a str> {
        let connection = inbox.pages.connection.as_ref()?;
        let device = &connection.device;
        if device.revoked
            || device.expires_at_ms <= EpochMs::now().as_millis()
            || !device.scopes.contains(&MobileScope::Read)
            || !device.scopes.contains(&MobileScope::Prompt)
            || connection.submit.is_none()
            || inbox.reader.is_none()
            || inbox.pages.tab != Tab::Threads
            || inbox.commands.busy()
            || inbox.commands.terminal.is_some()
            || inbox.opening.is_some()
            || inbox.capture.active()
            || inbox.changes.is_some()
            || (!matches!(self.route, Route::Existing(_))
                && (!device.scopes.contains(&MobileScope::LinkedDrafts)
                    || !inbox.draft_errors.is_empty()))
            || inbox
                .outbox
                .as_ref()
                .is_some_and(|queue| !queue.accepts_draft_link())
        {
            return None;
        }
        let drafts = connection.drafts.as_ref()?;
        if matches!(self.route, Route::Create(_)) {
            return Some("");
        }
        let id = self.thread()?;
        if id.is_empty()
            || inbox.draft_errors.contains_key(id)
            || (matches!(self.route, Route::Existing(_))
                && !inbox.threads.iter().any(|t| t.id == id))
        {
            return None;
        }
        Some(drafts.values.get(id).map_or("", String::as_str))
    }
}

impl Paired {
    fn can_offer(&self, offer: &Offer) -> bool {
        if self.link.is_some() || self.incoming.is_some() || offer.epoch != self.next_retry {
            return false;
        }
        match &self.screen {
            Screen::Open(inbox) => offer.destination(inbox).is_some(),
            Screen::Choose(hosts, _) => {
                self.recover_saved
                    && (offer.can_choose(hosts) || self.present.is_some() && offer.can_pair())
            }
            Screen::Setup(setup::Page::Intro) => {
                self.recover_saved && self.present.is_some() && offer.can_pair()
            }
            Screen::Loading => self.recover_saved,
            Screen::Waiting(page) => page.connecting(),
            _ => false,
        }
    }

    pub(super) fn prompt_link(&self, url: &str) -> Option<Action> {
        let parsed = match parse_prompt_link(url) {
            Ok(link) => link?,
            Err(error) => {
                return self
                    .can_report_link_error()
                    .then(|| action(Link::Invalid(error)))
            }
        };
        let offer = Offer::parse(url, self.next_retry, parsed)?;
        self.can_offer(&offer)
            .then(|| action(Link::Review(Arc::new(offer))))
    }

    fn can_report_link_error(&self) -> bool {
        self.link.is_none()
            && self.incoming.is_none()
            && match &self.screen {
                Screen::Open(inbox) => inbox.opening.is_none() && inbox.commands.terminal.is_none(),
                Screen::Loading => self.recover_saved,
                Screen::Waiting(page) => page.connecting(),
                Screen::Choose(_, _) => true,
                _ => false,
            }
    }

    pub(super) fn attach_link(&mut self, inbox: &Inbox) {
        if let Some(review) = &mut self.link {
            if let Some(expected) = review.offer.destination(inbox) {
                let offer = Arc::make_mut(&mut review.offer);
                offer.epoch = self.next_retry;
                offer.key = Uuid::new_v4();
                review.from_chooser = false;
                review.expected = expected.to_owned();
            } else {
                self.link = None;
            }
        }
    }

    pub(super) fn pause_link(&mut self, cx: &mut Context<Action>) {
        if let Some(review) = &mut self.link {
            if review.saving() {
                review.phase = Phase::RefreshAfterSave;
            } else if review.phase == Phase::Reading {
                cx.cancel("linked-history");
                review.phase = Phase::Ready;
                review.error = Some("Opening interrupted. Review and try again.");
            }
        }
    }

    pub(super) fn clear_link(&mut self, cx: &mut Context<Action>) {
        self.link = None;
        self.link_error = None;
        cx.cancel("linked-history");
    }

    pub(super) fn link_action(&mut self, event: Link, cx: &mut Context<Action>) {
        if let Link::Invalid(error) = event {
            if self.can_report_link_error() {
                self.link_error = Some(error);
            }
            return;
        }
        if matches!(event, Link::DismissError) {
            self.link_error = None;
            return;
        }
        if let Link::Review(offer) = event {
            if self.can_offer(&offer) {
                self.link_error = None;
                let mut review = Review::new(offer);
                if let Screen::Open(inbox) = &mut self.screen {
                    let Some(previous) = review.offer.destination(inbox) else {
                        return;
                    };
                    review.expected = previous.to_owned();
                    inbox.set_foreground(false, cx);
                }
                self.link = Some(Box::new(review));
                if let Screen::Choose(hosts, _) = &self.screen {
                    self.show_hosts(hosts.clone());
                }
            }
            return;
        }
        if let Link::Pair(id) | Link::ChooseAnother(id) = event {
            let Some(review) = &mut self.link else { return };
            if !self.foreground
                || self.present.is_none()
                || review.key() != id
                || !review.can_pair()
            {
                return;
            }
            match (&self.screen, event) {
                (Screen::Choose(..), Link::Pair(_)) => {
                    Arc::make_mut(&mut review.offer).key = Uuid::new_v4();
                    review.from_chooser = true;
                    self.screen = Screen::Setup(setup::Page::Intro);
                }
                (Screen::Setup(setup::Page::Intro), Link::ChooseAnother(_))
                    if review.from_chooser =>
                {
                    Arc::make_mut(&mut review.offer).key = Uuid::new_v4();
                    review.from_chooser = false;
                    self.reload_hosts(cx);
                }
                _ => (),
            }
            return;
        }
        if let (Screen::Setup(setup::Page::Intro), Link::Dismiss(id)) = (&self.screen, &event) {
            if self.link.as_ref().is_some_and(|review| review.key() == *id) {
                self.clear_link(cx);
            }
            return;
        }
        if let (Screen::Choose(hosts, _), Link::Dismiss(id)) = (&self.screen, &event) {
            if self
                .link
                .as_ref()
                .is_some_and(|review| review.offer.key == *id)
            {
                self.link = None;
                self.show_hosts(hosts.clone());
            }
            return;
        }
        let (Some(review), Screen::Open(inbox)) = (&mut self.link, &mut self.screen) else {
            return;
        };
        let offer = &review.offer;
        let key = offer.key;
        match event {
            Link::Dismiss(id) if id == key && !review.saving() => {
                cx.cancel("linked-history");
                self.link = None;
                inbox.set_foreground(self.foreground, cx);
            }
            Link::Prepare(id) if id == key && self.foreground && review.phase == Phase::Ready => {
                let Route::Create(target) = &offer.route else {
                    return;
                };
                if offer.destination(inbox).is_none() {
                    cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                    return;
                }
                if inbox.prepare_link(offer.clone(), target.clone(), cx) {
                    self.link = None;
                    inbox.set_foreground(true, cx);
                } else {
                    review.error = Some("Couldn’t prepare the draft. Try again.");
                }
            }
            Link::Open(id) if id == key && self.foreground && review.phase == Phase::Ready => {
                let Some(previous) = offer.destination(inbox) else {
                    cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                    return;
                };
                if review.expected != previous {
                    review.error = Some("The saved draft changed. Reopen the link to review it.");
                    return;
                }
                let Some(read) = inbox.reader.clone() else {
                    return;
                };
                let Some(thread) = offer.thread().map(str::to_owned) else {
                    return;
                };
                let prepared = match &offer.route {
                    Route::Prepared(_, link) => inbox
                        .pages
                        .connection
                        .as_ref()
                        .map(|c| (c.read.clone(), link.clone())),
                    _ => None,
                };
                review.phase = Phase::Reading;
                review.error = None;
                cx.latest("linked-history", move || {
                    if let Some((check, expected)) = prepared {
                        match check(Request::Link(expected.link_id)) {
                            Ok(Data::Linked(actual)) if actual == *expected => {}
                            Err(reason) => return action(Link::Loaded(key, Err(reason))),
                            _ => return action(Link::Loaded(key, Err(Failure::Access))),
                        }
                    }
                    action(Link::Loaded(key, read(&thread, None).map(Arc::new)))
                });
            }
            Link::Loaded(id, result)
                if id == key && self.foreground && review.phase == Phase::Reading =>
            {
                review.phase = Phase::Ready;
                let page = match result {
                    Ok(page) if Some(page.thread.id.as_str()) == offer.thread() => page,
                    Err(Failure::Unavailable) => {
                        review.error =
                            Some("Couldn’t open this thread. Check the connection and try again.");
                        return;
                    }
                    Ok(_) | Err(Failure::Access) => {
                        cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                        return;
                    }
                    Err(Failure::Storage) => {
                        cx.emit(Action::Connection(Event::Failed(Failure::Storage)));
                        return;
                    }
                };
                let Some(previous) = offer.destination(inbox) else {
                    cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                    return;
                };
                if review.expected != previous {
                    review.error = Some("The saved draft changed. Reopen the link to review it.");
                    return;
                }
                let Some(prompt) = &offer.prompt else {
                    self.finish_link(page, false, cx);
                    return;
                };
                let mut text = review.expected.clone();
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&prompt.text);
                if text.len() > RESPONSE_BYTES {
                    review.error =
                        Some("The combined draft is too long. Shorten it and try again.");
                    return;
                }
                let thread = page.thread.id.clone();
                let expected = review.expected.clone();
                if let Some(write) = inbox.save_link.clone() {
                    if !cx.submit("linked-save", move || {
                        let saved = write(&thread, &expected, &text).map(|()| (page, text));
                        action(Link::Saved(key, saved))
                    }) {
                        review.error = Some("Another draft is being saved. Try again.");
                        return;
                    }
                } else {
                    let Some(drafts) = inbox
                        .pages
                        .connection
                        .as_ref()
                        .and_then(|c| c.drafts.as_ref())
                    else {
                        return;
                    };
                    let saved = (drafts.save)(&thread, &text).map(|()| (page, text));
                    cx.emit(action(Link::Saved(key, saved)));
                }
                review.phase = Phase::Saving;
            }
            Link::Saved(id, result) if id == key && review.saving() => {
                let refresh = review.phase == Phase::RefreshAfterSave;
                review.phase = Phase::Ready;
                let (page, text) = match result {
                    Ok(saved) => saved,
                    Err(Failure::Access) => {
                        cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                        return;
                    }
                    Err(_) => {
                        review.error =
                            Some("Couldn’t update the saved draft. Check it before trying again.");
                        return;
                    }
                };
                let Some(previous) = offer.destination(inbox) else {
                    cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                    return;
                };
                if previous != review.expected {
                    review.error = Some("The saved draft changed. Reopen the link to review it.");
                    return;
                }
                let Some(drafts) = inbox
                    .pages
                    .connection
                    .as_mut()
                    .and_then(|c| c.drafts.as_mut())
                else {
                    return;
                };
                drafts.values.insert(page.thread.id.clone(), text);
                self.finish_link(page, refresh, cx);
            }
            _ => {}
        }
    }

    fn finish_link(
        &mut self,
        page: Arc<MobileThreadSnapshot>,
        refresh: bool,
        cx: &mut Context<Action>,
    ) {
        let Screen::Open(inbox) = &mut self.screen else {
            return;
        };
        let index = inbox.include_thread(&page.thread);
        self.link = None;
        inbox.close(cx);
        inbox.opened = Some(index);
        if refresh {
            inbox.reading = true;
        } else {
            inbox.apply_snapshot(index, page, cx);
            cx.focus("message");
        }
        inbox.set_foreground(self.foreground, cx);
    }
}
