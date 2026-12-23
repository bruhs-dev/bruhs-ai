use super::*;
use model::{
    CredentialScope, LoginInput, TotpInput, VaultBruh, VaultCreate, VaultKind, VaultSecretInput,
    VaultUpdate,
};

pub enum VaultOperation {
    List,
    Create(Box<VaultCreate>),
    Update(Box<VaultEntry>, Box<VaultUpdate>),
    Check(Box<VaultEntry>),
    Delete(Box<VaultEntry>),
}

pub struct VaultRequest {
    pub operation: VaultOperation,
    pub bruh: Option<VaultBruh>,
}

#[derive(Clone)]
pub enum VaultReply {
    Listed(VaultListing),
    Providers(sources::Outcome),
    Saved(Box<VaultEntry>),
    Deleted,
    Checked(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VaultProblem {
    OwnerOnly,
    OldService,
    Changed,
    Uncertain,
    Failed(&'static str),
}

pub trait VaultHost: Send + Sync {
    fn providers(&self, _request: &sources::Request) -> sources::Outcome {
        Err(sources::Error::Unavailable)
    }
    fn vault(&self, request: &VaultRequest) -> Result<VaultReply, VaultProblem>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_vault(mut self, host: impl VaultHost + 'static) -> Self {
        self.owner.vault = Some(Arc::new(host));
        self
    }
}

impl VaultOperation {
    fn scope(&self) -> Option<&CredentialScope> {
        match self {
            Self::List => None,
            Self::Create(body) => Some(&body.scope),
            Self::Update(entry, _) | Self::Check(entry) | Self::Delete(entry) => Some(&entry.scope),
        }
    }

    fn bruh(&self, listing: &VaultListing) -> Option<VaultBruh> {
        if let Some(CredentialScope::Bruh { agent_id }) = self.scope() {
            listing
                .bruhs
                .iter()
                .find(|b| &b.agent_id == agent_id)
                .cloned()
        } else {
            None
        }
    }
}

impl VaultRequest {
    pub(super) fn new(operation: VaultOperation, listing: &VaultListing) -> Self {
        Self {
            bruh: operation.bruh(listing),
            operation,
        }
    }
    pub fn verify(&self, listing: &VaultListing) -> Result<(), VaultProblem> {
        let stale = VaultProblem::Changed;
        if self.operation.bruh(listing) != self.bruh {
            return Err(stale);
        }
        let entry = match &self.operation {
            VaultOperation::List => return Ok(()),
            VaultOperation::Create(body) => {
                if matches!(body.scope, CredentialScope::Bruh { .. }) && self.bruh.is_none() {
                    return Err(stale);
                }
                if let CredentialScope::Project { path } = &body.scope {
                    if !std::path::Path::new(path).is_absolute() {
                        return Err(VaultProblem::Failed(model::ENTER_PROJECT));
                    }
                }
                if matches!(body.secret, VaultSecretInput::AppToken { .. }) {
                    return Err(stale);
                }
                return Ok(());
            }
            VaultOperation::Update(entry, body) if entry.kind.editable() => {
                body.validate(&entry.kind).map_err(VaultProblem::Failed)?;
                entry
            }
            VaultOperation::Check(entry) if model::vault_row(entry, &listing.bruhs).checkable => {
                entry
            }
            VaultOperation::Delete(entry) => entry,
            _ => return Err(stale),
        };
        let mut found = listing.entries.iter().filter(|e| e.id == entry.id);
        if found.next() != Some(entry.as_ref())
            || found.next().is_some()
            || matches!(entry.id.as_str(), "" | "." | "..")
            || entry.id.contains(['/', '\\'])
        {
            return Err(stale);
        }
        Ok(())
    }
}

fn wipe(value: &mut String) {
    drop(SecretText::new(std::mem::take(value)));
}
impl Drop for VaultRequest {
    fn drop(&mut self) {
        let secret = match &mut self.operation {
            VaultOperation::Create(body) => &mut body.secret,
            VaultOperation::Update(_, body) => &mut body.secret,
            _ => return,
        };
        match secret {
            VaultSecretInput::Value { value: Some(value) } => wipe(value),
            VaultSecretInput::Login {
                fields: LoginInput::Saved { password, totp, .. },
                ..
            } => {
                if let Some(value) = password {
                    wipe(value);
                }
                if let TotpInput::Set { setup } = totp {
                    wipe(setup);
                }
            }
            VaultSecretInput::AppToken {
                token, key, params, ..
            } => {
                for value in token.iter_mut().chain(key).chain(params.values_mut()) {
                    wipe(value);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn message(error: VaultProblem) -> &'static str {
    match error {
        VaultProblem::OwnerOnly => model::OPEN_FROM_OWN_ADDRESS,
        VaultProblem::OldService => bruhs_models::crew::ServiceNotice::ServingOld.message(),
        VaultProblem::Changed => model::ENTRY_CHANGED,
        VaultProblem::Uncertain => model::MAY_HAVE_CHANGED,
        VaultProblem::Failed(message) => message,
    }
}

pub(super) fn has_totp(entry: &VaultEntry) -> bool {
    matches!(
        &entry.kind,
        VaultKind::Login(model::LoginMeta {
            fields: model::LoginFields::Saved { totp: true, .. },
            ..
        })
    )
}
