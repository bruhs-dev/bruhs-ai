use super::*;
use crate::{
    secret_sources::{Data, Operation, Reply, Request, Source},
    VaultHost,
};
use bruhs_models::{
    agent_extensions::{
        same_environment_name, valid_environment_name, AcpEnvironment, AcpVariable,
    },
    Uuid,
};
use peel::SecretText;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;
mod view;
const LIST: Key = "acp-variables";
const ADD: Key = "acp-add-variable";
const KIRO_KEY: &str = "KIRO_API_KEY";
const KIRO_ADD: Key = "kiro-add-api-key";
const NAME: Key = "acp-variable-name";
const VALUE: Key = "acp-variable-value";
const SECRET: Key = "acp-variable-secret";
const SOURCES: Key = "acp-variable-sources";
const REFERENCE: Key = "acp-variable-reference";
const LOAD: Key = "acp-read-sources";
const SOURCE_ERROR: &str =
    "Could not load 1Password accounts. Check Vault settings on the owner device.";

type Sources = BTreeMap<String, Source>;
type Host = Option<Arc<dyn VaultHost>>;

#[derive(Default, Clone)]
pub(super) struct Staged {
    pub(super) values: BTreeMap<Uuid, SecretText>,
    reviewed: BTreeMap<String, (String, Source)>,
}

fn sources(host: &Host) -> Option<Sources> {
    let reply = host
        .as_ref()?
        .providers(&Request {
            expected: Data::default(),
            op: Operation::Load,
        })
        .ok()?;
    let Reply::Loaded(data) = reply else {
        return None;
    };
    Some(data.sources)
}

impl Staged {
    pub(super) fn current(&self, host: &Host) -> bool {
        if self.reviewed.is_empty() {
            return true;
        }
        sources(host).is_some_and(|latest| {
            self.reviewed
                .values()
                .all(|(id, old)| latest.get(id) == Some(old))
        })
    }
}

#[derive(Default)]
pub(super) struct Variables {
    rows: Vec<u64>,
    pub(super) staged: Staged,
    form: Option<Box<Form>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Device,
    Plain,
    Reference,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Add(u64),
    KiroKey(u64),
    Open(u64),
    Name(String),
    Kind(u64, Kind),
    Secret(SecretText),
    Plain(String),
    Loaded(u64, Option<Sources>),
    Select(u64),
    Reference(String),
    Remove(u64),
    Done(u64),
}

struct Form {
    ticket: u64,
    index: Option<usize>,
    kind: Kind,
    shortcut: bool,
    name: String,
    text: String,
    secret: SecretText,
    device: bool,
    vault: bool,
    loading: bool,
    choices: Vec<(u64, String, Source)>,
    chosen: Option<String>,
    error: Option<&'static str>,
    removing: bool,
}

impl Form {
    fn value(&self, old: Option<(&String, &AcpVariable)>) -> Result<AcpVariable, &'static str> {
        match self.kind {
            Kind::Device => {
                if self.secret.is_empty() {
                    if let Some((original, AcpVariable::Device { revision })) = old {
                        if self.name.trim() == original {
                            return Ok(AcpVariable::Device {
                                revision: *revision,
                            });
                        }
                    }
                    return Err("Enter a value for a new or renamed device variable.");
                }
                if !self.device || self.secret.expose().contains('\0') {
                    return Err("Enter a valid device value.");
                }
                Ok(AcpVariable::Device {
                    revision: Uuid::new_v4(),
                })
            }
            Kind::Plain => {
                if self.text.contains('\0') {
                    return Err("A value cannot contain a NUL character.");
                }
                Ok(AcpVariable::Plain {
                    value: self.text.clone(),
                })
            }
            Kind::Reference => {
                let source = self.chosen.clone().ok_or("Choose a 1Password account.")?;
                let reference = self.text.trim().to_owned();
                let check = Request {
                    expected: Data {
                        sources: self
                            .choices
                            .iter()
                            .map(|(_, id, s)| (id.clone(), s.clone()))
                            .collect(),
                        ..Default::default()
                    },
                    op: Operation::Check {
                        source: source.clone(),
                        reference: reference.clone(),
                    },
                };
                if reference.chars().any(char::is_control) || check.validate().is_err() {
                    return Err("Enter a reference in the form op://vault/item/field.");
                }
                Ok(AcpVariable::OnePassword { source, reference })
            }
        }
    }

    fn commit(
        &mut self,
        env: &mut AcpEnvironment,
        staged: &mut Staged,
    ) -> Result<(), &'static str> {
        let old = self.index.and_then(|i| env.get_index(i));
        let name = self.name.trim().to_owned();
        let replacement = if self.removing {
            None
        } else {
            if !valid_environment_name(&name) {
                return Err(
                    "Start with a letter or underscore. Use letters, numbers and underscores only.",
                );
            }
            if env
                .keys()
                .enumerate()
                .any(|(i, other)| Some(i) != self.index && same_environment_name(&name, other))
            {
                return Err("This variable name is already in use.");
            }
            Some(self.value(old)?)
        };
        if let Some((key, _)) = old {
            staged.reviewed.remove(key);
        }
        if let Some(AcpVariable::OnePassword { source, .. }) = &replacement {
            let (_, _, s) = self
                .choices
                .iter()
                .find(|(_, id, _)| id == source)
                .ok_or(SOURCE_ERROR)?;
            staged
                .reviewed
                .insert(name.clone(), (source.clone(), s.clone()));
        }
        if let Some(AcpVariable::Device { revision }) = &replacement {
            if !self.secret.is_empty() {
                staged
                    .values
                    .insert(*revision, std::mem::take(&mut self.secret));
            }
        }
        let mut rows = std::mem::take(env).into_iter().collect::<Vec<_>>();
        if let Some(i) = self.index {
            rows.remove(i);
        }
        if let Some(value) = replacement {
            rows.insert(self.index.unwrap_or(rows.len()), (name, value));
        }
        *env = rows.into_iter().collect();
        staged.values.retain(|revision, _| {
            env.values()
                .any(|v| matches!(v,AcpVariable::Device{revision:key} if key==revision))
        });
        Ok(())
    }
    fn load(&mut self, host: Host, cx: &mut Context<Action>) {
        self.loading = true;
        let ticket = self.ticket;
        cx.latest(LOAD, move || {
            action(Event::Variable(Edit::Loaded(ticket, sources(&host))))
        });
    }
    fn fail(&mut self, message: &'static str, cx: &mut Context<Action>) {
        self.error = Some(message);
        cx.announce(message);
    }
}
impl Variables {
    pub(super) fn new(len: usize, catalog: &mut Catalog) -> Self {
        Self {
            rows: (0..len).map(|_| catalog.ticket()).collect(),
            ..Default::default()
        }
    }
    pub(super) fn editing(&self) -> bool {
        self.form.is_some()
    }
    pub(super) fn close(&mut self, saved: bool, cx: &mut Context<Action>) {
        cx.cancel(LOAD);
        let form = self.form.take();
        let was_edit = form.as_ref().is_some_and(|form| form.index.is_some());
        cx.focus(if was_edit && !self.rows.is_empty() {
            LIST
        } else if !saved && form.is_some_and(|f| f.shortcut && f.index.is_none()) {
            KIRO_ADD
        } else {
            ADD
        });
    }
}

impl Editor {
    pub(super) fn variable(
        &mut self,
        event: Edit,
        catalog: &mut Catalog,
        device: bool,
        vault: Host,
        cx: &mut Context<Action>,
    ) {
        let kiro = self.kiro();
        let expected = if kiro && self.original.is_none() {
            Step::Details
        } else {
            Step::Command
        };
        if self.step != expected {
            return;
        }
        let env = &mut self.draft.environment;
        let vars = &mut self.variables;
        let Some(f) = vars.form.as_mut() else {
            let adding_key = matches!(event, Edit::KiroKey(_));
            let index = match event {
                Edit::Add(id) if id == self.session => None,
                Edit::KiroKey(id)
                    if id == self.session && device && kiro && !env.contains_key(KIRO_KEY) =>
                {
                    None
                }
                Edit::Open(key) => {
                    let Some(i) = vars.rows.iter().position(|n| *n == key) else {
                        return;
                    };
                    Some(i)
                }
                _ => return,
            };
            let old = index.and_then(|i| env.get_index(i));
            let (kind, text) = match old {
                Some((name, AcpVariable::Plain { .. })) if kiro && name == KIRO_KEY => {
                    (Kind::Device, String::new())
                }
                Some((_, AcpVariable::Plain { value })) => (Kind::Plain, value.clone()),
                Some((_, AcpVariable::OnePassword { .. })) => (Kind::Reference, String::new()),
                _ => (Kind::Device, String::new()),
            };
            let mut form = Form {
                ticket: catalog.ticket(),
                index,
                kind,
                shortcut: adding_key
                    || kiro && kind != Kind::Plain && old.is_some_and(|(key, _)| key == KIRO_KEY),
                name: if adding_key {
                    KIRO_KEY.into()
                } else {
                    old.map_or_else(String::new, |(name, _)| name.clone())
                },
                text,
                secret: SecretText::default(),
                device,
                vault: vault.is_some(),
                loading: false,
                choices: vec![],
                chosen: None,
                error: None,
                removing: false,
            };
            if kind == Kind::Reference {
                form.load(vault, cx);
            }
            let focus = if !form.shortcut {
                NAME
            } else if device && kind == Kind::Device {
                SECRET
            } else if form.vault {
                "acp-variable-vault"
            } else {
                "acp-variable-cancel"
            };
            vars.form = Some(Box::new(form));
            cx.focus(focus);
            return;
        };
        if f.removing && !matches!(event, Edit::Done(_)) {
            return;
        }
        f.error = None;
        match event {
            Edit::Name(text) if !f.shortcut => f.name = text,
            Edit::Kind(id, kind) if id == f.ticket => {
                if (kind == Kind::Reference && !f.vault) || (kind == Kind::Device && !f.device) {
                    return;
                }
                if (kind == Kind::Plain && f.shortcut)
                    || (kind == f.kind && (kind != Kind::Reference || !f.choices.is_empty()))
                {
                    return;
                }
                cx.cancel(LOAD);
                f.ticket = catalog.ticket();
                f.kind = kind;
                f.text.clear();
                f.secret = SecretText::default();
                f.choices.clear();
                f.chosen = None;
                f.loading = false;
                match kind {
                    Kind::Reference => f.load(vault, cx),
                    Kind::Device => cx.focus(SECRET),
                    Kind::Plain => cx.focus(VALUE),
                }
            }
            Edit::Plain(text) if f.kind == Kind::Plain => f.text = text,
            Edit::Secret(value) if f.kind == Kind::Device && f.device => f.secret = value,
            Edit::Loaded(ticket, reply)
                if f.kind == Kind::Reference && ticket == f.ticket && f.loading =>
            {
                f.loading = false;
                let Some(sources) = reply else {
                    f.fail(SOURCE_ERROR, cx);
                    return;
                };
                f.choices = sources
                    .into_iter()
                    .map(|(id, s)| (catalog.ticket(), id, s))
                    .collect();
                if f.choices.is_empty() {
                    f.fail("Set up a 1Password account in Vault first.", cx);
                    return;
                }
                if let Some((_, AcpVariable::OnePassword { source, reference })) =
                    f.index.and_then(|i| env.get_index(i))
                {
                    if f.choices.iter().any(|(_, id, _)| id == source) {
                        f.chosen = Some(source.clone());
                        f.text.clone_from(reference);
                    } else {
                        f.fail(
                            "This account is no longer configured. Choose another account.",
                            cx,
                        );
                    }
                }
            }
            Edit::Select(key) if f.kind == Kind::Reference => {
                if let Some((_, id, _)) = f.choices.iter().find(|(k, _, _)| *k == key) {
                    if f.chosen.as_ref() != Some(id) {
                        f.text.clear();
                    }
                    f.chosen = Some(id.clone());
                    cx.focus(REFERENCE);
                }
            }
            Edit::Reference(text) if f.kind == Kind::Reference && f.chosen.is_some() => {
                f.text = text
            }
            Edit::Remove(id) if id == f.ticket && f.index.is_some() => {
                f.removing = true;
                f.ticket = catalog.ticket();
                cx.cancel(LOAD);
                cx.focus("acp-variable-cancel");
            }
            Edit::Done(id) if id == f.ticket => {
                if !f.removing && kiro && f.kind == Kind::Plain && f.name.trim() == KIRO_KEY {
                    f.fail("Use Sensitive or 1Password for a Kiro API key.", cx);
                    return;
                }
                if let Err(error) = f.commit(env, &mut vars.staged) {
                    f.fail(error, cx);
                    return;
                }
                vars.rows = (0..env.len()).map(|_| catalog.ticket()).collect();
                vars.close(true, cx);
            }
            _ => {}
        }
    }
}
