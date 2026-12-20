use super::{Action, Conversation, Live, Sidebar};
use bruhs_models::{
    connections::ConnectionState,
    secrets::{forget_offered, SecretDecision, SecretRequest},
};
use peel::{Context, SecretText};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

mod card;

type Delivery = Pin<Box<dyn Future<Output = Outcome>>>;

const DELIVERY: peel::Key = "secret-delivery";
const EMPTY: &str = "Enter a credential to continue.";
const UNCONNECTED: &str = "Connect an account before approving this operation.";
const RETRY: &str = "Enter the credential again or decline.";

static CLEARS: AtomicU64 = AtomicU64::new(0);

fn next_clear() -> u64 {
    CLEARS.fetch_add(1, Ordering::Relaxed) + 1
}

/// What the host did with one credential decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The request is answered, here or on another surface.
    Resolved,
    /// Forget saved removed the saved value; the request still waits.
    Forgotten,
    /// The decision was refused; the message says why.
    Failed(String),
}

/// A turn's request for a credential or a connected account.
///
/// It holds only the displayable request. A decision, which may carry the
/// credential value, is moved into `deliver` and never kept in Peel state,
/// logs or checkpoints.
#[derive(Clone)]
pub struct Secret {
    request: Arc<SecretRequest>,
    deliver: Arc<dyn Fn(SecretDecision) -> Delivery + Send + Sync>,
}

impl Secret {
    /// `deliver` hands one explicit decision to the host and resolves to
    /// its [`Outcome`]. It is called only after a choice.
    pub fn new<F: Future<Output = Outcome> + 'static>(
        request: SecretRequest,
        deliver: impl Fn(SecretDecision) -> F + Send + Sync + 'static,
    ) -> Self {
        Self {
            request: Arc::new(request),
            deliver: Arc::new(move |decision| Box::pin(deliver(decision))),
        }
    }

    /// The request id the host resolves.
    pub fn id(&self) -> &str {
        &self.request.id
    }

    /// What the card may show: the operation, folder and saved sources.
    pub fn request(&self) -> &SecretRequest {
        &self.request
    }

    /// Send one decision to the host. The decision is dropped once sent.
    pub fn deliver(&self, decision: SecretDecision) -> impl Future<Output = Outcome> {
        (self.deliver)(decision)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Once,
    Save,
    Saved,
    Forget,
    Connection,
    Decline,
}

#[derive(Clone)]
pub(crate) enum Command {
    Value(SecretText),
    Reveal,
    Choose(Choice),
    Delivered {
        key: u64,
        id: String,
        outcome: Outcome,
    },
}

#[derive(Default)]
pub(super) struct Slot {
    card: Option<Card>,
    clear: u64,
}

struct Card {
    secret: Secret,
    request: SecretRequest,
    value: SecretText,
    busy: bool,
    error: Option<String>,
    shown: bool,
}

impl Slot {
    pub(super) fn open(&self) -> bool {
        self.card.is_some()
    }

    fn close(&mut self) {
        if self.card.take().is_some() {
            self.clear = next_clear();
        }
    }

    fn wipe(&mut self) {
        if let Some(card) = self.card.as_mut() {
            card.shown = false;
            if !card.value.is_empty() {
                card.value = SecretText::default();
                self.clear = next_clear();
            }
        }
    }
}

impl Conversation {
    pub(super) fn secret_request(&mut self, secret: Secret) -> crate::alerts::Reason {
        match &mut self.secret.card {
            Some(card) if card.request.id == secret.id() => {
                card.request = secret.request().clone();
                card.secret = secret;
            }
            _ => {
                self.secret.close();
                self.secret.card = Some(Card {
                    request: secret.request().clone(),
                    secret,
                    value: SecretText::default(),
                    busy: false,
                    error: None,
                    shown: false,
                });
                self.secret.clear = next_clear();
            }
        }
        crate::alerts::Reason::Input
    }

    pub(super) fn secret_resolved(&mut self, id: &str) {
        if self
            .secret
            .card
            .as_ref()
            .is_some_and(|card| card.request.id == id)
        {
            self.secret.close();
        }
    }

    pub(super) fn clear_secret(&mut self, key: u64, cx: &mut Context<Action>) {
        cx.cancel_local_for(DELIVERY, key);
        self.secret.close();
    }
}

impl Live {
    pub(crate) fn secret_pending(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_some_and(|c| c.secret.card.is_some())
    }
}

impl Sidebar {
    pub(crate) fn secret_command(&mut self, command: Command, cx: &mut Context<Action>) {
        let current = self.threads[&self.current].key;
        let Some(live) = self.live.as_mut() else {
            return;
        };
        match command {
            Command::Value(value) => {
                let Some(slot) = live.conversations.get_mut(&current).map(|c| &mut c.secret) else {
                    return;
                };
                match slot.card.as_mut() {
                    Some(card) if card.busy => slot.clear = next_clear(),
                    Some(card) => card.value = value,
                    None => {}
                }
            }
            Command::Reveal => {
                if let Some(card) = live
                    .conversations
                    .get_mut(&current)
                    .and_then(|c| c.secret.card.as_mut())
                    .filter(|card| !card.busy)
                {
                    card.shown = !card.shown;
                }
            }
            Command::Choose(choice) => {
                if let Some(state) = live.conversations.get_mut(&current) {
                    choose(current, &mut state.secret, choice, cx);
                }
            }
            Command::Delivered { key, id, outcome } => {
                let Some(slot) = live.conversations.get_mut(&key).map(|c| &mut c.secret) else {
                    return;
                };
                let Some(card) = slot
                    .card
                    .as_mut()
                    .filter(|card| card.busy && card.request.id == id)
                else {
                    return;
                };
                card.busy = false;
                match outcome {
                    Outcome::Resolved => slot.close(),
                    Outcome::Forgotten => {
                        if forget_offered(&card.request) {
                            card.request.saved_available = false;
                            card.request.saved_source = None;
                        }
                    }
                    Outcome::Failed(error) => {
                        cx.announce(&shown_error(&card.request, &error));
                        card.error = Some(error);
                    }
                }
                self.refresh_shelves();
            }
        }
    }

    pub(crate) fn reconcile_secret(&mut self) {
        let current = self.threads[&self.current].key;
        if let Some(live) = self.live.as_mut() {
            for (key, state) in &mut live.conversations {
                if *key != current {
                    state.secret.wipe();
                }
            }
        }
    }
}

fn shown_error(request: &SecretRequest, error: &str) -> String {
    if request.connection.is_some() {
        error.to_owned()
    } else {
        format!("{error} {RETRY}")
    }
}

fn choose(key: u64, slot: &mut Slot, choice: Choice, cx: &mut Context<Action>) {
    let Some(card) = slot.card.as_mut().filter(|card| !card.busy) else {
        return;
    };
    let fail = |card: &mut Card, cx: &mut Context<Action>, error: &str| {
        cx.announce(&shown_error(&card.request, error));
        card.error = Some(error.to_owned());
    };
    if matches!(choice, Choice::Once | Choice::Save) && card.value.is_empty() {
        return fail(card, cx, EMPTY);
    }
    let decision = match choice {
        Choice::Connection => {
            let Some(id) = card
                .request
                .connection
                .as_deref()
                .filter(|connection| connection.state == ConnectionState::Connected)
                .and_then(|connection| connection.id.clone())
            else {
                return fail(card, cx, UNCONNECTED);
            };
            SecretDecision::UseConnection { id }
        }
        Choice::Once | Choice::Save => SecretDecision::Provide {
            value: std::mem::take(&mut card.value).into_unprotected(),
            save: choice == Choice::Save,
        },
        Choice::Saved => SecretDecision::UseSaved,
        Choice::Forget => SecretDecision::ForgetSaved,
        Choice::Decline => SecretDecision::Decline,
    };
    card.value = SecretText::default();
    card.shown = false;
    slot.clear = next_clear();
    card.busy = true;
    card.error = None;
    let id = card.request.id.clone();
    let delivery = card.secret.deliver(decision);
    cx.local_for(DELIVERY, key, async move {
        Action::Secret(Command::Delivered {
            key,
            id,
            outcome: delivery.await,
        })
    });
}
