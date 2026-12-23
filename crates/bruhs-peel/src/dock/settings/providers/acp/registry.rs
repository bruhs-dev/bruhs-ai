use super::*;
use bruhs_models::agent_extensions::{AcpVariable, RegistryOrigin};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
mod tests;
mod view;

pub(super) const SEARCH: Key = "acp-registry-query";
pub(super) const EXEC: Key = "acp-registry-executable";
const AUTH: Key = "acp-registry-auth-method";
const RESULTS: Key = "acp-registry-results";
const IDENTIFIER: Key = "acp-registry-id";
const LOOKUP: Key = "acp-registry-load";
const PREPARE: Key = "acp-registry-prepare";
const PREPARE_BUTTON: Key = "acp-registry-confirm";
const BROWSE: Key = "acp-source-registry";
const UNAVAILABLE: &str = "Could not load the ACP Registry. Check your connection and refresh.";
const ADDED: &str = "This registry agent has already been added.";

/// An immutable release in the host's compatible ACP Registry catalog.
pub trait RegistryAgent: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn origin(&self) -> RegistryOrigin;
    fn search_rank(&self, query: &str) -> Option<u8>;
    /// Prepare only the reviewed release and return its local launcher, without running it.
    fn prepare(&self, cancel: &AtomicBool) -> io::Result<String>;
}

/// A snapshot of compatible releases and registry IDs already in this environment.
pub struct RegistryCatalog {
    pub agents: Vec<Arc<dyn RegistryAgent>>,
    pub cached: bool,
    pub added: HashSet<String>,
}

type Loaded = Option<Arc<RegistryCatalog>>;

#[derive(Clone)]
pub(crate) enum Choice {
    Browse(u64),
    Refresh(u64),
    Search(String),
    Manual(u64, bool),
    Id(String),
    Find(u64),
    Review(u64),
    Install(u64),
    Loaded(u64, Loaded),
    Prepared(u64, Option<String>),
    Override(String),
    Auth(String),
}

#[derive(Default)]
pub(super) struct Picker {
    ticket: u64,
    loading: bool,
    cached: bool,
    entries: Vec<Entry>,
    matches: Vec<u64>,
    query: String,
    manual: bool,
    id: String,
    selected: Option<u64>,
    pending: Option<Pending>,
    prepared: Option<(u64, Box<Editor>)>,
}

struct Entry {
    key: u64,
    agent: Arc<dyn RegistryAgent>,
    origin: RegistryOrigin,
    added: bool,
}

struct Pending(Arc<AtomicBool>);
impl Drop for Pending {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn choose(choice: Choice) -> Action {
    action(Event::Registry(choice))
}

impl Picker {
    fn update(&mut self) {
        let mut hits = self
            .entries
            .iter()
            .filter(|entry| {
                !matches!(
                    entry.origin.agent_id.as_str(),
                    "codex-acp"
                        | "claude-acp"
                        | "cursor"
                        | "antigravity-acp"
                        | "grok-build"
                        | "opencode"
                        | "opencode-v2"
                )
            })
            .filter_map(|entry| Some((entry.agent.search_rank(&self.query)?, entry.key)))
            .collect::<Vec<_>>();
        hits.sort_by_key(|(rank, _)| *rank);
        self.matches = hits.into_iter().map(|(_, key)| key).collect();
    }

    fn load(
        &mut self,
        catalog: &mut Catalog,
        host: Arc<dyn RuntimeHost>,
        refresh: bool,
        cx: &mut Context<Action>,
    ) {
        self.ticket = catalog.ticket();
        self.loading = true;
        self.selected = None;
        let ticket = self.ticket;
        cx.latest(LOOKUP, move || {
            choose(Choice::Loaded(
                ticket,
                host.registry(refresh).ok().map(Arc::new),
            ))
        });
    }

    fn loaded(&mut self, data: &RegistryCatalog, catalog: &mut Catalog) {
        self.cached = data.cached;
        self.prepared = None;
        self.entries = data
            .agents
            .iter()
            .map(|agent| {
                let origin = agent.origin();
                Entry {
                    key: catalog.ticket(),
                    agent: agent.clone(),
                    added: data.added.contains(&origin.agent_id)
                        || catalog.has_origin(&origin.agent_id),
                    origin,
                }
            })
            .collect();
        self.update();
    }
    fn selected(&self) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| Some(entry.key) == self.selected)
    }
    fn focus(&self) -> Key {
        if self.manual {
            IDENTIFIER
        } else {
            SEARCH
        }
    }
}

impl Catalog {
    fn has_origin(&self, id: &str) -> bool {
        self.entries.iter().any(|(_, e)| {
            e.instance
                .registry
                .as_ref()
                .is_some_and(|origin| origin.agent_id == id)
        })
    }
}

impl Editor {
    pub(super) fn command_focus(&self) -> Key {
        if self.draft.registry.is_some() {
            EXEC
        } else {
            COMMAND
        }
    }

    pub(super) fn normalize_origin(origin: &mut RegistryOrigin) -> Result<(), String> {
        for field in [&mut origin.executable_override, &mut origin.auth_method_id] {
            *field = field
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        if origin
            .executable_override
            .as_deref()
            .is_some_and(|s| s.starts_with('-') || s.chars().any(char::is_control))
        {
            return Err("Enter a valid executable override or leave it blank.".into());
        }
        if origin
            .auth_method_id
            .as_deref()
            .is_some_and(|s| s.chars().any(char::is_control))
        {
            return Err("Enter a valid ACP authentication method ID.".into());
        }
        Ok(())
    }
    pub(super) fn cancel_registry(&mut self, cx: &mut Context<Action>) {
        if self.picker.is_some() {
            self.picker = None;
            cx.cancel(LOOKUP);
            cx.cancel(PREPARE);
        }
    }

    pub(super) fn registry_back(&mut self, catalog: &mut Catalog, cx: &mut Context<Action>) {
        if let Some(p) = self.picker.as_mut() {
            if p.pending.take().is_some() {
                cx.cancel(PREPARE);
                p.ticket = catalog.ticket();
                cx.focus(PREPARE_BUTTON);
            } else if p.selected.take().is_some() {
                p.ticket = catalog.ticket();
                cx.focus(p.focus());
            } else if p.manual {
                p.manual = false;
                if !p.loading {
                    p.ticket = catalog.ticket();
                }
                cx.focus(SEARCH);
            } else {
                self.picker = None;
                cx.cancel(LOOKUP);
                cx.focus(BROWSE);
            }
            return;
        }
        if let Some(mut local) = self.manual.take() {
            std::mem::swap(self, &mut local);
            self.session = catalog.ticket();
            if let Some(p) = self.picker.as_mut() {
                if let Some(key) = p.selected.take() {
                    p.prepared = Some((key, local));
                }
                p.ticket = catalog.ticket();
                cx.focus(p.focus());
            }
        }
    }

    fn open_prepared(
        &mut self,
        mut proposed: Box<Self>,
        catalog: &mut Catalog,
        cx: &mut Context<Action>,
    ) {
        std::mem::swap(self, &mut proposed);
        self.manual = Some(proposed);
        self.session = catalog.ticket();
        cx.focus(EXEC);
    }

    pub(super) fn registry(
        &mut self,
        event: Choice,
        catalog: &mut Catalog,
        host: Arc<dyn RuntimeHost>,
        cx: &mut Context<Action>,
    ) {
        if self.step != Step::Command || self.variables.editing() && self.draft.registry.is_none() {
            return;
        }
        if let Some(origin) = &mut self.draft.registry {
            match event {
                Choice::Override(s) => origin.executable_override = Some(s),
                Choice::Auth(s) => origin.auth_method_id = Some(s),
                _ => return,
            }
            self.error = None;
            return;
        }
        if !self.registry_enabled || self.original.is_some() || !host.offers_registry() {
            return;
        }
        let Some(p) = self.picker.as_mut() else {
            if matches!(event, Choice::Browse(id) if id == self.session) {
                self.error = None;
                let mut picker = Picker::default();
                picker.load(catalog, host, false, cx);
                self.picker = Some(Box::new(picker));
                cx.focus(SEARCH);
            }
            return;
        };
        if p.pending.is_some() && !matches!(event, Choice::Prepared(..)) {
            return;
        }
        let result = match event {
            Choice::Loaded(ticket, result) if p.loading && ticket == p.ticket => {
                p.loading = false;
                if let Some(data) = result {
                    p.loaded(&data, catalog);
                    cx.announce(&p.status());
                    Ok(())
                } else {
                    p.cached = !p.entries.is_empty();
                    Err(UNAVAILABLE)
                }
            }
            Choice::Refresh(id) if id == p.ticket && !p.loading && p.selected.is_none() => {
                p.load(catalog, host, true, cx);
                Ok(())
            }
            Choice::Search(text) if !p.manual && p.selected.is_none() => {
                p.query = text;
                p.update();
                Ok(())
            }
            Choice::Manual(id, manual) if id == p.ticket && !p.loading && p.selected.is_none() => {
                p.manual = manual;
                p.ticket = catalog.ticket();
                cx.focus(p.focus());
                Ok(())
            }
            Choice::Id(text) if p.manual && p.selected.is_none() => {
                p.id = text;
                Ok(())
            }
            Choice::Find(id)
                if id == p.ticket && p.manual && !p.loading && p.selected.is_none() =>
            {
                let entry = p.entries.iter().find(|e| e.origin.agent_id == p.id.trim());
                p.review(entry.map(|e| e.key), catalog, cx)
            }
            Choice::Review(key)
                if !p.manual
                    && p.selected.is_none()
                    && !p.loading
                    && p.matches.iter().take(20).any(|k| *k == key) =>
            {
                p.review(Some(key), catalog, cx)
            }
            Choice::Install(id) if id == p.ticket => {
                let Some(entry) = p.selected() else { return };
                if entry.added || catalog.has_origin(&entry.origin.agent_id) {
                    Err(ADDED)
                } else {
                    let key = entry.key;
                    if p.prepared.as_ref().is_some_and(|(k, _)| *k == key) {
                        if let Some((_, prepared)) = p.prepared.take() {
                            self.open_prepared(prepared, catalog, cx);
                        }
                    } else {
                        let agent = entry.agent.clone();
                        let stop = Arc::new(AtomicBool::new(false));
                        p.pending = Some(Pending(stop.clone()));
                        let ticket = catalog.ticket();
                        p.ticket = ticket;
                        cx.latest(PREPARE, move || {
                            let command = if stop.load(Ordering::Acquire) {
                                None
                            } else {
                                agent.prepare(&stop).ok()
                            };
                            choose(Choice::Prepared(ticket, command))
                        });
                        cx.focus("acp-registry-cancel");
                    }
                    Ok(())
                }
            }
            Choice::Prepared(id, command) if id == p.ticket && p.pending.take().is_some() => {
                let Some(entry) = p.selected() else { return };
                if catalog.has_origin(&entry.origin.agent_id) {
                    Err(ADDED)
                } else if let Some(command) = command.filter(|s| {
                    std::path::Path::new(s).is_absolute() && !s.chars().any(char::is_control)
                }) {
                    let mut prepared =
                        Box::new(Editor::new(catalog.ticket(), None, self.device_values));
                    prepared.draft.command = command;
                    let origin = &entry.origin;
                    prepared.draft.name = entry.agent.name().to_owned();
                    prepared.draft.id = suggested(&origin.agent_id);
                    if let Some(defaults) = &origin.defaults {
                        prepared.draft.args.clone_from(&defaults.args);
                        prepared.args = defaults.args.join("\n");
                        prepared.draft.environment = defaults
                            .environment
                            .iter()
                            .map(|(k, v)| (k.clone(), AcpVariable::Plain { value: v.clone() }))
                            .collect();
                        prepared.variables =
                            environment::Variables::new(prepared.draft.environment.len(), catalog);
                    }
                    prepared.draft.registry = Some(origin.clone());
                    self.open_prepared(prepared, catalog, cx);
                    Ok(())
                } else {
                    Err("Could not prepare this release. Check the package manager or refresh the registry.")
                }
            }
            _ => return,
        };
        self.error = result.err().map(str::to_owned);
        if let Some(error) = &self.error {
            cx.announce(error);
        }
    }
}

pub(super) fn suggested(id: &str) -> String {
    id.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase()
}

impl Picker {
    fn review(
        &mut self,
        key: Option<u64>,
        catalog: &mut Catalog,
        cx: &mut Context<Action>,
    ) -> Result<(), &'static str> {
        let Some(entry) = self.entries.iter().find(|e| Some(e.key) == key) else {
            return Err("Enter a compatible agent ID from the ACP Registry.");
        };
        if entry.added || catalog.has_origin(&entry.origin.agent_id) {
            return Err(ADDED);
        }
        self.ticket = catalog.ticket();
        self.selected = key;
        cx.focus("acp-registry-back");
        Ok(())
    }
}
