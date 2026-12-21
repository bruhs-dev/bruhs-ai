use super::*;
use crate::companion::pages::Tab;
use bruhs_models::{
    logic::app_link::{parse_prompt_link, LinkedPrompt, PromptDestination},
    mobile::{MobileScope, RESPONSE_BYTES},
    EpochMs, Uuid,
};

mod view;

pub type SaveLink = Arc<dyn Fn(&str, &str, &str) -> Result<(), Failure> + Send + Sync>;

pub struct Offer {
    key: Uuid,
    epoch: u64,
    thread: String,
    prompt: LinkedPrompt,
}

#[derive(Clone)]
pub enum Link {
    Review(Arc<Offer>),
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
    phase: Phase,
    error: Option<&'static str>,
}

impl Review {
    pub(super) fn saving(&self) -> bool {
        matches!(self.phase, Phase::Saving | Phase::RefreshAfterSave)
    }
}

impl Offer {
    fn parse(url: &str, epoch: u64) -> Option<Self> {
        let parsed = parse_prompt_link(url).ok()??;
        let PromptDestination::Thread(thread) = parsed.destination else {
            return None;
        };
        let prompt = parsed.prompt?;
        let encoded = url.split_once('?')?.1.strip_prefix("prompt=")?;
        if encoded.contains(['&', '#'])
            || prompt.text.contains('\u{fffd}')
            || encoded.split('%').skip(1).any(|s| {
                s.as_bytes()
                    .get(..2)
                    .is_none_or(|bytes| !bytes.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return None;
        }
        Some(Self {
            key: Uuid::new_v4(),
            epoch,
            thread,
            prompt,
        })
    }

    fn destination<'a>(&self, inbox: &'a Inbox) -> Option<(u64, &'a str)> {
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
            || inbox.draft_errors.contains_key(&self.thread)
            || inbox
                .outbox
                .as_ref()
                .is_some_and(|queue| !queue.accepts_draft_link())
        {
            return None;
        }
        let index = inbox
            .threads
            .iter()
            .position(|thread| thread.id == self.thread)?;
        let previous = connection
            .drafts
            .as_ref()?
            .values
            .get(&self.thread)
            .map_or("", String::as_str);
        Some((u64::try_from(index).ok()?, previous))
    }
}

impl Paired {
    fn can_offer(&self, offer: &Offer) -> bool {
        if self.link.is_some() || self.incoming.is_some() || offer.epoch != self.next_retry {
            return false;
        }
        match &self.screen {
            Screen::Open(inbox) => offer.destination(inbox).is_some(),
            Screen::Loading => self.recover_saved,
            Screen::Waiting(page) => page.connecting(),
            _ => false,
        }
    }

    pub(super) fn prompt_link(&self, url: &str) -> Option<Action> {
        let offer = Offer::parse(url, self.next_retry)?;
        self.can_offer(&offer)
            .then(|| action(Link::Review(Arc::new(offer))))
    }

    pub(super) fn attach_link(&mut self, inbox: &Inbox) {
        if let Some(review) = &mut self.link {
            if let Some((_, expected)) = review.offer.destination(inbox) {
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
        cx.cancel("linked-history");
    }

    pub(super) fn link_action(&mut self, event: Link, cx: &mut Context<Action>) {
        if let Link::Review(offer) = event {
            if self.can_offer(&offer) {
                let mut review = Review {
                    offer,
                    expected: String::new(),
                    phase: Phase::Ready,
                    error: None,
                };
                if let Screen::Open(inbox) = &mut self.screen {
                    let Some((_, previous)) = review.offer.destination(inbox) else {
                        return;
                    };
                    review.expected = previous.to_owned();
                    inbox.set_foreground(false, cx);
                }
                self.link = Some(Box::new(review));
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
            Link::Open(id) if id == key && self.foreground && review.phase == Phase::Ready => {
                let Some((_, previous)) = offer.destination(inbox) else {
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
                let thread = offer.thread.clone();
                review.phase = Phase::Reading;
                review.error = None;
                cx.latest("linked-history", move || {
                    action(Link::Loaded(key, read(&thread, None).map(Arc::new)))
                });
            }
            Link::Loaded(id, result)
                if id == key && self.foreground && review.phase == Phase::Reading =>
            {
                review.phase = Phase::Ready;
                let page = match result {
                    Ok(page) if page.thread.id == offer.thread => page,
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
                let Some((_, previous)) = offer.destination(inbox) else {
                    cx.emit(Action::Connection(Event::Failed(Failure::Access)));
                    return;
                };
                if review.expected != previous {
                    review.error = Some("The saved draft changed. Reopen the link to review it.");
                    return;
                }
                let mut text = review.expected.clone();
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&offer.prompt.text);
                if text.len() > RESPONSE_BYTES {
                    review.error =
                        Some("The combined draft is too long. Shorten it and try again.");
                    return;
                }
                let thread = offer.thread.clone();
                let expected = review.expected.clone();
                if let Some(write) = self.save_link.clone() {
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
                let Some((index, previous)) = offer.destination(inbox) else {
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
                drafts.values.insert(offer.thread.clone(), text);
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
            _ => {}
        }
    }
}
