use bruhs_models::{
    apps::{AppConnect, AppReplace, AppsListing},
    crew::{toggle_grant, AppGrant, MAX_APP_GRANTS},
    vault::CredentialScope,
};
use peel::SecretText;
use std::collections::HashSet;
use std::sync::{Arc, Weak};

/// Failure categories deliberately omit provider messages, URLs and response bodies.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Offline,
    Denied,
    Refused,
    Unsupported,
    Stale,
    Unknown,
}

impl Failure {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Offline => "The local service is unavailable. Check the service and refresh.",
            Self::Denied => "Only the owner of this computer can manage plugins.",
            Self::Refused => {
                "The service refused this change. Check the account, token and permissions."
            }
            Self::Unsupported => "Update the local service to manage plugins.",
            Self::Stale => "These accounts or grants changed. Refresh and review the new settings.",
            Self::Unknown => "Couldn’t confirm this change. Refresh before trying again.",
        }
    }
}

/// Each write-only token belongs to this request until its worker finishes.
pub enum Operation {
    Test(String),
    Disconnect(String),
    Connect(AppConnect),
    Replace(String, AppReplace),
    Grant {
        agent: String,
        grant: AppGrant,
        on: bool,
    },
}

impl Drop for Operation {
    fn drop(&mut self) {
        let token = match self {
            Self::Connect(form) => &mut form.token,
            Self::Replace(_, form) => &mut form.token,
            _ => return,
        };
        drop(SecretText::new(std::mem::take(token)));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Tested(bool),
    Changed,
}

/// Calls run off the UI thread. Implementations must use the local owner service.
pub trait Host: Send + Sync {
    fn list(&self) -> Result<AppsListing, Failure>;
    fn apply(&self, operation: &Operation) -> Result<Outcome, Failure>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_plugins(mut self, host: impl Host + 'static) -> Self {
        self.plugins = Some(Arc::new(host));
        self
    }
}

pub(super) fn listing(host: &dyn Host) -> Result<Arc<AppsListing>, Failure> {
    let listing = host.list()?;
    let mut accounts = HashSet::new();
    let mut agents = HashSet::new();
    if listing.accounts.iter().any(|a| {
        !accounts.insert(&a.id)
            || toggle_grant(&[], &a.id, false, MAX_APP_GRANTS).is_err()
            || matches!(a.scope, CredentialScope::Project { .. })
    }) || listing.bruhs.iter().any(|b| {
        !agents.insert(&b.agent_id) || bruhs_models::ids::validate_id(&b.agent_id).is_err()
    }) {
        return Err(Failure::Stale);
    }
    Ok(Arc::new(listing))
}

pub(crate) struct Saved {
    pub listing: Arc<AppsListing>,
    pub tested: Option<(String, bool)>,
    pub message: &'static str,
}

pub(super) fn perform(
    page: &Weak<()>,
    host: &dyn Host,
    expected: &AppsListing,
    operation: &Operation,
) -> Result<Saved, Failure> {
    if page.upgrade().is_none() || listing(host)?.as_ref() != expected || page.upgrade().is_none() {
        return Err(Failure::Stale);
    }
    let outcome = host.apply(operation)?;
    let fresh = listing(host).map_err(|_| Failure::Unknown)?;
    let submitted = match operation {
        Operation::Replace(_, form) => Some(form.token.as_str()),
        Operation::Connect(form) => Some(form.token.as_str()),
        _ => None,
    };
    if submitted.is_some_and(|token| {
        fresh
            .accounts
            .iter()
            .any(|a| a.account.contains(token) || a.name.contains(token))
            || fresh.bruhs.iter().any(|b| b.name.contains(token))
    }) {
        return Err(Failure::Unknown);
    }
    let mut tested = None;
    let message = match (operation, outcome) {
        (Operation::Test(id), Outcome::Tested(ok)) => {
            let old = expected
                .accounts
                .iter()
                .find(|a| a.id == *id)
                .ok_or(Failure::Stale)?;
            if !fresh.accounts.iter().any(|a| {
                a.id == *id && a.app == old.app && a.account == old.account && a.scope == old.scope
            }) {
                return Err(Failure::Stale);
            }
            tested = Some((id.clone(), ok));
            if ok {
                "Test passed."
            } else {
                "Test failed. Check the plugin’s permissions or reconnect."
            }
        }
        (Operation::Grant { agent, grant, on }, Outcome::Changed)
            if fresh.bruhs.iter().any(|b| {
                b.agent_id == *agent && bruhs_models::crew::grant_switch_on(b, grant) == *on
            }) =>
        {
            if *on {
                "Access granted."
            } else {
                "Access removed."
            }
        }
        (Operation::Disconnect(id), Outcome::Changed)
            if !fresh.accounts.iter().any(|a| a.id == *id)
                && !fresh.bruhs.iter().any(|b| b.apps.contains(id)) =>
        {
            "Account disconnected."
        }
        (Operation::Connect(form), Outcome::Changed)
            if fresh.accounts.iter().any(|a| {
                a.app == form.app
                    && a.scope == form.scope
                    && !expected.accounts.iter().any(|old| old.id == a.id)
            }) =>
        {
            "Account connected."
        }
        (Operation::Replace(id, _), Outcome::Changed)
            if fresh.accounts.iter().any(|a| {
                a.id == *id
                    && expected.accounts.iter().any(|old| {
                        old.id == a.id
                            && old.account == a.account
                            && old.app == a.app
                            && old.scope == a.scope
                    })
            }) =>
        {
            tested = Some((id.clone(), true));
            "Token replaced."
        }
        _ => return Err(Failure::Unknown),
    };
    Ok(Saved {
        listing: fresh,
        tested,
        message,
    })
}
