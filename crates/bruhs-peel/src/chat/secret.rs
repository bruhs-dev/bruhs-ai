use bruhs_models::secrets::{SecretDecision, SecretRequest};
use std::{future::Future, pin::Pin, sync::Arc};

type Delivery = Pin<Box<dyn Future<Output = Outcome>>>;

pub(super) const UNSUPPORTED: &str =
    "Credential requests are not supported yet. The turn was stopped.";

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
