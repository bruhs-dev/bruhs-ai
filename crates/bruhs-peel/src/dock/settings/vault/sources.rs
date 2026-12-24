use super::{act, Action, Change, Context, Key, State};
use bruhs_models::{agent::AgentProvider, Uuid};
mod service;
#[cfg(all(test, target_os = "macos"))]
mod tests;
mod view;
pub use service::{Binding, Data, Error, Operation, Outcome, Reply, Request, Source};
use Operation as Op;

pub(super) const LINK: Key = "vault-providers";
pub(super) const BACK: Key = "secret-providers-back";
const LIST: Key = "secret-providers-list";
const ADD: Key = "secret-provider-add";
const NAME: Key = "secret-provider-name";
const ACCOUNT: Key = "secret-provider-account";
const VARS: Key = "secret-provider-variables";
const TARGET: Key = "secret-provider-target";
const SOURCE: Key = "secret-provider-source";
const VARIABLE: Key = "secret-provider-variable";
const FIELD: Key = "secret-provider-reference";
const OPTIONS: Key = "secret-provider-options";
const CANCEL: Key = "secret-provider-cancel";
const SAVE: Key = "secret-provider-save";

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Target,
    Source,
}
#[derive(Clone)]
pub(crate) enum Event {
    Open,
    Reload,
    Select(u64),
    Add,
    Reveal(u64),
    Edit(u64),
    Remove(u64),
    NewBinding(u64),
    EditBinding(u64),
    Name(String),
    DefaultAccount,
    Account(String),
    Choose(Picker),
    Pick(u64),
    Variable(String),
    Instance(String),
    Reference(String),
    Save(u64),
    Check(u64),
    Unbind(u64),
    Confirm(u64),
}
fn event(e: Event) -> Action {
    act(Change::Sources(e))
}

struct Provider {
    id: String,
    source: Source,
    default_account: bool,
}
struct Variable {
    binding: Binding,
    original: Option<Binding>,
    runtime: AgentProvider,
    instance: String,
}
enum Form {
    Provider(Provider),
    Variable(Variable),
}

#[derive(Default)]
pub(super) struct Page {
    data: Data,
    ready: bool,
    first: u64,
    selected: Option<u64>,
    revealed: bool,
    editor: Option<(u64, Form)>,
    picker: Option<(u64, Picker)>,
    review: Option<(u64, Operation)>,
    error: Option<Error>,
    notice: Option<&'static str>,
}
impl Page {
    /// Nothing has arrived yet, so there is no choice to protect from a change.
    pub(super) fn loading(&self) -> bool {
        !self.ready && self.error.is_none()
    }
    fn source(&self) -> Option<(&String, &Source)> {
        self.data
            .sources
            .iter()
            .nth(offset(self.selected?, self.first)?)
    }
    fn variables(&self) -> impl Iterator<Item = (u64, &Binding)> {
        let selected = self.source().map(|(key, _)| key);
        let first = self.first + self.data.sources.len() as u64;
        self.data
            .bindings
            .iter()
            .enumerate()
            .filter(move |(_, b)| Some(&b.source) == selected)
            .map(move |(index, b)| (first + index as u64, b))
    }
    fn review(&mut self, op: Operation, state: &mut State, cx: &mut Context<Action>) {
        self.review = Some((state.reserve(1), op));
        cx.focus(CANCEL);
    }
    pub(super) fn finish(&mut self, result: Outcome, state: &mut State, cx: &mut Context<Action>) {
        match result {
            Ok(Reply::Loaded(data)) => {
                let selected = match &self.review {
                    Some((_, Op::Save(id, _))) => Some(id.clone()),
                    Some((_, Op::Bind(binding))) => Some(binding.source.clone()),
                    _ => self.source().map(|(id, _)| id.clone()),
                };
                let first = state.reserve(data.sources.len() + data.bindings.len());
                let selected = data
                    .sources
                    .keys()
                    .position(|id| Some(id) == selected.as_ref())
                    .map(|i| first + i as u64);
                *self = Self {
                    first,
                    selected,
                    data,
                    ready: true,
                    notice: self.review.is_some().then_some("Changes saved."),
                    ..Default::default()
                };
            }
            Ok(Reply::Consumers(list)) => {
                if let Some((id, _)) = self.source() {
                    self.review(Op::Remove(id.clone(), list), state, cx);
                }
                return;
            }
            Ok(Reply::Checked) => self.notice = Some("1Password could read this field."),
            Err(problem) => {
                if matches!(problem, Error::Changed | Error::Unavailable | Error::Failed) {
                    *self = Self::default();
                }
                self.review = None;
                self.error = Some(problem);
            }
        }
        cx.focus_first_available(vec![SAVE, LIST, ADD, BACK]);
    }
    pub(super) fn back(&mut self, cx: &mut Context<Action>) -> bool {
        self.error = None;
        self.notice = None;
        self.revealed = false;
        if let Some((_, picker)) = self.picker.take() {
            cx.focus(match picker {
                Picker::Source => SOURCE,
                Picker::Target => TARGET,
            });
        } else if self.review.take().is_some() {
            cx.focus_first_available(vec![SAVE, "secret-provider-remove", BACK]);
        } else if let Some((_, form)) = self.editor.take() {
            cx.focus_first_available(match form {
                Form::Provider(_) => vec!["secret-provider-edit", ADD],
                Form::Variable(var) if var.original.is_some() => vec![VARS, BACK],
                Form::Variable(_) => vec!["secret-provider-new-variable", BACK],
            });
        } else if let Some(id) = self.selected.take() {
            cx.focus(LIST);
            cx.select(LIST, id);
        } else {
            return false;
        }
        true
    }
    fn edit(&mut self, form: Form, state: &mut State, cx: &mut Context<Action>) {
        self.revealed = false;
        cx.focus(match &form {
            Form::Provider(_) => NAME,
            Form::Variable(v) if v.original.is_some() => FIELD,
            Form::Variable(_) => TARGET,
        });
        self.editor = Some((state.reserve(1), form));
    }
    fn request(&self, op: Op) -> Request {
        Request {
            expected: self.data.clone(),
            op,
        }
    }
    pub(super) fn update(
        &mut self,
        event: Event,
        state: &mut State,
        cx: &mut Context<Action>,
    ) -> Option<Request> {
        if let Some((id, op)) = &self.review {
            return matches!(event,Event::Confirm(n) if n==*id).then(|| self.request(op.clone()));
        }
        if let Some((first, picker)) = self.picker {
            if let Event::Pick(n) = event {
                let index = offset(n, first)?;
                let (_, Form::Variable(v)) = self.editor.as_mut()? else {
                    return None;
                };
                match picker {
                    Picker::Target => v.runtime = *AgentProvider::ALL.get(index)?,
                    Picker::Source => {
                        let id = self.data.sources.keys().nth(index)?;
                        if *id != v.binding.source {
                            v.binding.source.clone_from(id);
                            v.binding.reference = v
                                .original
                                .as_ref()
                                .filter(|old| old.source == *id)
                                .map(|old| old.reference.clone())
                                .unwrap_or_default();
                        }
                    }
                }
                self.back(cx);
            }
            return None;
        }
        if self.editor.is_some() {
            return self.form_event(event, state, cx);
        }
        if matches!(event, Event::Reload) {
            *self = Self::default();
            return Some(Request::load());
        }
        if !self.ready {
            return None;
        }
        self.notice = None;
        self.error = None;
        match event {
            Event::Select(n)
                if self.selected.is_none() && offset(n, self.first)? < self.data.sources.len() =>
            {
                self.selected = Some(n);
                cx.focus(BACK);
            }
            Event::Add if self.selected.is_none() => self.edit(
                Form::Provider(Provider {
                    id: Uuid::new_v4().to_string(),
                    source: Source::default(),
                    default_account: true,
                }),
                state,
                cx,
            ),
            Event::Reveal(n) if self.selected == Some(n) => self.revealed = !self.revealed,
            Event::Edit(n) if self.selected == Some(n) => {
                let (id, s) = self.source()?;
                self.edit(
                    Form::Provider(Provider {
                        id: id.clone(),
                        source: s.clone(),
                        default_account: s.account.is_empty(),
                    }),
                    state,
                    cx,
                );
            }
            Event::Remove(n) if self.selected == Some(n) => {
                let id = self.source()?.0.clone();
                self.revealed = false;
                return Some(self.request(Op::Consumers(id)));
            }
            Event::NewBinding(n) if self.selected == Some(n) => {
                self.edit(
                    Form::Variable(Variable::new(self.source()?.0, None)),
                    state,
                    cx,
                );
            }
            Event::EditBinding(n) => {
                let (_, binding) = self.variables().find(|(i, _)| *i == n)?;
                self.edit(
                    Form::Variable(Variable::new(&binding.source, Some(binding))),
                    state,
                    cx,
                );
            }
            _ => {}
        }
        None
    }
    fn form_event(
        &mut self,
        event: Event,
        state: &mut State,
        cx: &mut Context<Action>,
    ) -> Option<Request> {
        let (id, form) = self.editor.as_mut()?;
        self.error = None;
        self.notice = None;
        let op = match (form, event) {
            (Form::Provider(p), Event::Name(value)) => {
                p.source.name = value;
                return None;
            }
            (Form::Provider(p), Event::Account(value)) if !p.default_account => {
                p.source.account = value;
                return None;
            }
            (Form::Provider(p), Event::DefaultAccount) => {
                p.default_account = !p.default_account;
                if !p.default_account {
                    cx.focus(ACCOUNT);
                }
                return None;
            }
            (Form::Provider(p), Event::Save(n)) if n == *id => {
                if !p.default_account && p.source.account.trim().is_empty() {
                    self.error = Some(Error::Invalid("Enter a sign-in address or account ID."));
                    cx.focus(ACCOUNT);
                    return None;
                }
                Op::Save(
                    p.id.clone(),
                    Source {
                        name: p.source.name.trim().into(),
                        account: if p.default_account {
                            String::new()
                        } else {
                            p.source.account.trim().into()
                        },
                    },
                )
            }
            (Form::Variable(v), Event::Variable(value)) if v.original.is_none() => {
                v.binding.variable = value;
                return None;
            }
            (Form::Variable(v), Event::Instance(value)) if v.original.is_none() => {
                v.instance = value;
                return None;
            }
            (Form::Variable(v), Event::Reference(value)) => {
                v.binding.reference = value;
                return None;
            }
            (Form::Variable(v), Event::Choose(picker)) => {
                let count = match picker {
                    Picker::Target if v.original.is_none() => AgentProvider::ALL.len(),
                    Picker::Source => self.data.sources.len(),
                    Picker::Target => return None,
                };
                self.picker = Some((state.reserve(count), picker));
                cx.focus(OPTIONS);
                return None;
            }
            (Form::Variable(v), Event::Save(n)) if n == *id => Op::Bind(v.submitted()),
            (Form::Variable(v), Event::Check(n)) if n == *id => Op::Check {
                source: v.binding.source.clone(),
                reference: v.binding.reference.trim().into(),
            },
            (Form::Variable(v), Event::Unbind(n)) if n == *id => Op::Unbind(v.original.clone()?),
            _ => return None,
        };
        if let Err(e) = self.data.validate(&op) {
            self.error = Some(e);
            cx.focus(CANCEL);
        } else if matches!(op, Op::Check { .. }) {
            return Some(self.request(op));
        } else {
            self.review(op, state, cx);
        }
        None
    }
}

fn offset(n: u64, first: u64) -> Option<usize> {
    usize::try_from(n.checked_sub(first)?).ok()
}
impl Variable {
    fn new(source: &str, old: Option<&Binding>) -> Self {
        let binding = old.cloned().unwrap_or_else(|| Binding {
            source: source.into(),
            ..Default::default()
        });
        Self {
            runtime: binding.target.parse().unwrap_or(AgentProvider::Claude),
            instance: binding
                .target
                .strip_prefix("acp/")
                .unwrap_or_default()
                .into(),
            binding,
            original: old.cloned(),
        }
    }
    fn submitted(&self) -> Binding {
        let mut b = self.binding.clone();
        if self.original.is_none() {
            b.target = if self.runtime == AgentProvider::Acp {
                format!("acp/{}", self.instance.trim())
            } else {
                self.runtime.as_str().into()
            };
            b.variable = b.variable.trim().into();
        }
        b.reference = b.reference.trim().into();
        b
    }
}
