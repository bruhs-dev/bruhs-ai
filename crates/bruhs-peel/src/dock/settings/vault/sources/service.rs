use super::AgentProvider;
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Data {
    pub sources: BTreeMap<String, Source>,
    pub bindings: Vec<Binding>,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub account: String,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Binding {
    pub source: String,
    pub reference: String,
    pub target: String,
    pub variable: String,
}

pub struct Request {
    pub expected: Data,
    pub op: Operation,
}
#[derive(Clone)]
pub enum Operation {
    Load,
    Consumers(String),
    Save(String, Source),
    Remove(String, Vec<String>),
    Bind(Binding),
    Unbind(Binding),
    Check { source: String, reference: String },
}
#[derive(Clone)]
pub enum Reply {
    Loaded(Data),
    Consumers(Vec<String>),
    Checked,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Changed,
    Invalid(&'static str),
    Failed,
    CheckFailed,
}
pub type Outcome = Result<Reply, Error>;

impl Error {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Secret providers require the local desktop owner.",
            Self::Changed => "The configuration changed. Refresh and review it again.",
            Self::Invalid(message) => message,
            Self::Failed => "Could not complete the request. Refresh and check the configuration.",
            Self::CheckFailed => {
                "Could not read the field. Check the reference and unlock 1Password on this Mac."
            }
        }
    }
}

impl Request {
    pub(in crate::dock::settings::vault) fn load() -> Self {
        Self {
            expected: Data::default(),
            op: Operation::Load,
        }
    }
    pub fn validate(&self) -> Result<(), Error> {
        self.expected.validate(&self.op)
    }
}
impl Data {
    pub(super) fn existing(&self, b: &Binding) -> Option<&Binding> {
        self.bindings
            .iter()
            .find(|old| old.target == b.target && old.variable == b.variable)
    }

    pub(super) fn validate(&self, op: &Operation) -> Result<(), Error> {
        let present = |id: &str| {
            self.sources
                .contains_key(id)
                .then_some(())
                .ok_or(Error::Changed)
        };
        match op {
            Operation::Load => Ok(()),
            Operation::Save(id, s) => {
                let old = self.sources.get(id);
                if s.name.trim().is_empty() {
                    return Err(Error::Invalid("Enter a name."));
                }
                if old.is_none_or(|other| other.name != s.name) {
                    if s.name.chars().count() > 64
                        || !s.name.bytes().any(|c| c.is_ascii_alphanumeric())
                    {
                        return Err(Error::Invalid(
                            "Use up to 64 characters and include a letter or digit.",
                        ));
                    }
                    if self
                        .sources
                        .iter()
                        .any(|(key, other)| key != id && other.name.eq_ignore_ascii_case(&s.name))
                    {
                        return Err(Error::Invalid("A provider with this name already exists."));
                    }
                }
                if !s.account.is_empty()
                    && old.is_none_or(|other| other.account != s.account)
                    && (s.account.len() > 253
                        || !s.account.as_bytes()[0].is_ascii_alphanumeric()
                        || !s
                            .account
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-')))
                {
                    return Err(Error::Invalid(
                        "Use an account shorthand, sign-in address without https://, or ID.",
                    ));
                }
                Ok(())
            }
            Operation::Consumers(id) | Operation::Remove(id, _) => present(id),
            Operation::Check { source, reference } => {
                present(source)?;
                reference_shape(reference)
            }
            Operation::Bind(b) => {
                present(&b.source)?;
                if let Some(id) = b.target.strip_prefix("acp/") {
                    if id.trim().is_empty() || id.contains('/') {
                        return Err(Error::Invalid("Enter an ACP instance ID."));
                    }
                } else if !b
                    .target
                    .parse::<AgentProvider>()
                    .is_ok_and(|r| r != AgentProvider::Acp)
                {
                    return Err(Error::Invalid("Select an agent."));
                }
                bruhs_models::secrets::validate_credential_variable(&b.variable)
                    .map_err(Error::Invalid)?;
                if b.variable.starts_with("OP_") {
                    return Err(Error::Invalid("This variable is reserved for the host."));
                }
                reference_shape(&b.reference)
            }
            Operation::Unbind(b) => {
                present(&b.source)?;
                (self.existing(b) == Some(b))
                    .then_some(())
                    .ok_or(Error::Changed)
            }
        }
    }
}

fn reference_shape(value: &str) -> Result<(), Error> {
    value
        .strip_prefix("op://")
        .is_some_and(|path| {
            path.split('/').count() >= 3 && path.split('/').all(|s| !s.trim().is_empty())
        })
        .then_some(())
        .ok_or(Error::Invalid(
            "Enter a reference in the form op://vault/item/field.",
        ))
}
