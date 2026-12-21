use super::*;
use bruhs_models::{
    apps::{self, AppAccount, AppsListing, PluginRow},
    crew::{apps_ready, grant_switch_on, toggle_grant, AppGrant, MAX_APP_GRANTS},
    vault::{CredentialScope, FormScope},
};
use peel::SecretText;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Weak,
};

mod service;
#[cfg(all(test, target_os = "macos"))]
mod tests;
mod view;
use service::Saved;
pub use service::{Failure, Host, Operation, Outcome};

pub(super) const LINK: Key = "settings-plugins";
pub(super) const TITLE: &str = apps::APPS_TITLE;
const LIST: Key = "plugins-list";
pub(super) const LOAD: Key = "plugins-load";
const SAVE: Key = "plugins-save";
const FILTER: Key = "plugins-filter";
const REFRESH: Key = "plugins-refresh";
const BACK: Key = "plugin-back";
const TOKEN: Key = "plugin-token";
const GRANTS: Key = "plugin-grants";

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn Host>>,
    next: u64,
    saving: bool,
}
impl State {
    fn nonce(&mut self) -> u64 {
        self.next = self.next.checked_add(1).expect("plugin request id");
        self.next
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Loaded(Weak<()>, Result<Arc<AppsListing>, Failure>),
    Saved(Weak<()>, Arc<Result<Saved, Failure>>),
    Query(String),
    Choose(u64),
    Back,
    Test,
    Add,
    Replace,
    Disconnect,
    Grant(u64),
    Confirm(u64),
    Name(String),
    Scope,
    Agent(u64),
    Token(SecretText),
    Submit(u64),
    Help(u64),
    HelpOpened(u64, bool),
}

fn act(change: Change) -> Action {
    edit(Edit::Plugins(change))
}

enum Review {
    Disconnect,
    Grant { index: usize, on: bool },
}
struct Form {
    owner: Arc<()>,
    replace: bool,
    name: String,
    agent: Option<usize>,
    token: SecretText,
    nonce: u64,
}

impl Form {
    fn request(
        &mut self,
        app: &'static str,
        account: Option<&AppAccount>,
        listing: &AppsListing,
    ) -> Result<Operation, &'static str> {
        let mut typed = apps::ConnectForm {
            app,
            name: self.name.clone(),
            scope: if self.agent.is_some() {
                FormScope::Bruh
            } else {
                FormScope::Global
            },
            bruh: self
                .agent
                .and_then(|i| listing.bruhs.get(i))
                .map(|b| b.agent_id.clone())
                .unwrap_or_default(),
            values: BTreeMap::new(),
        };
        if !self.token.expose().trim().is_empty() && self.name.contains(self.token.expose().trim())
        {
            return Err("Use an account name that doesn’t contain the token.");
        }
        typed
            .values
            .insert("token", std::mem::take(&mut self.token).into_unprotected());
        let result = if self.replace {
            account.ok_or(apps::INVALID_APP_ACCOUNT).and_then(|a| {
                apps::replace_request(&typed.values)
                    .map(|form| Operation::Replace(a.id.clone(), form))
            })
        } else {
            apps::connect_request(&typed).map(Operation::Connect)
        };
        if let Some(value) = typed.values.remove("token") {
            let original = SecretText::new(value);
            if result.is_err() {
                self.token = original;
            }
        }
        result
    }
}

type OpenHelp = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Default)]
pub(in crate::dock) struct Page {
    help: Option<OpenHelp>,
    owner: Arc<()>,
    unavailable: bool,
    loading: bool,
    listing: Option<Arc<AppsListing>>,
    notice: Option<&'static str>,
    tests: HashMap<String, bool>,
    query: String,
    rows: Rows,
    targets: HashMap<u64, PluginRow>,
    selected: Option<PluginRow>,
    form: Option<Form>,
    review: Option<(u64, Review)>,
    agents: Rows,
    agent_keys: HashMap<u64, usize>,
}

impl Sidebar {
    fn plugin_host(&self) -> Option<Arc<dyn Host>> {
        self.dock.plugins.host.clone().filter(|_| {
            cfg!(target_os = "macos")
                && self.live.as_ref().is_some_and(|l| !l.read_only_store())
                && (!self.dock.library.available() || self.dock.library.writable)
        })
    }
    pub(super) fn open_plugins(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.overlay = Overlay::Settings(origin);
        let host = self.plugin_host();
        self.dock.settings = Settings {
            plugins: Some(Box::new(Page {
                unavailable: host.is_none(),
                help: self.dock.about.as_ref().map(|service| service.open.clone()),
                ..Default::default()
            })),
            ..Default::default()
        };
        cx.focus(LINK);
        self.edit_plugins(Change::Refresh, cx);
    }
    pub(super) fn edit_plugins(&mut self, change: Change, cx: &mut Context<Action>) {
        let host = self.plugin_host();
        let state = &mut self.dock.plugins;
        if let Change::Saved(..) = change {
            if !state.saving {
                return;
            }
            state.saving = false;
        }
        let visible = matches!(self.dock.overlay, Overlay::Settings(_));
        let Some(page) = self
            .dock
            .settings
            .plugins
            .as_deref_mut()
            .filter(|_| visible)
        else {
            return;
        };
        let Some(host) = host else {
            *page = Page {
                unavailable: true,
                ..Default::default()
            };
            return;
        };
        if page.unavailable || state.saving {
            return;
        }
        page.update(change, state, host, cx);
    }
}
impl Page {
    fn same(&self, owner: &Weak<()>) -> bool {
        Weak::ptr_eq(owner, &Arc::downgrade(&self.owner))
    }
    pub(super) fn hide_sensitive(&mut self) {
        if self.form.is_some() || self.review.is_some() {
            self.hide_form();
            self.selected = None;
            self.notice = None;
        }
    }
    fn hide_form(&mut self) {
        self.form = None;
        self.review = None;
        if matches!(self.selected, Some(PluginRow::App(_))) {
            self.selected = None;
        }
    }
    pub(super) fn back(&self) -> Option<Action> {
        self.selected.as_ref().map(|_| act(Change::Back))
    }
    fn load(&mut self, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        self.hide_form();
        self.loading = true;
        self.selected = None;
        self.notice = None;
        self.listing = None;
        self.tests.clear();
        let owner = Arc::downgrade(&self.owner);
        cx.latest(LOAD, move || {
            let result = if owner.upgrade().is_some() {
                service::listing(host.as_ref())
            } else {
                Err(Failure::Stale)
            };
            act(Change::Loaded(owner, result))
        });
    }
    fn save(
        &mut self,
        operation: Operation,
        host: Arc<dyn Host>,
        state: &mut State,
        cx: &mut Context<Action>,
    ) {
        let Some(expected) = self.listing.clone() else {
            return;
        };
        let owner = Arc::downgrade(&self.owner);
        self.hide_form();
        self.notice = None;
        state.saving = cx.submit(SAVE, move || {
            let result = service::perform(&owner, host.as_ref(), &expected, &operation);
            act(Change::Saved(owner, Arc::new(result)))
        });
        if !state.saving {
            self.notice = Some("Another change is still pending. Refresh to try again.");
        }
    }
    fn finish(
        &mut self,
        result: &Result<Saved, Failure>,
        state: &mut State,
        cx: &mut Context<Action>,
    ) {
        match result {
            Ok(saved) => {
                self.tests.retain(|id, _| {
                    saved.listing.accounts.iter().any(|a| {
                        a.id == *id
                            && self
                                .listing
                                .as_ref()
                                .is_some_and(|list| list.accounts.contains(a))
                    })
                });
                if let Some((id, ok)) = &saved.tested {
                    self.tests.insert(id.clone(), *ok);
                }
                self.listing = Some(saved.listing.clone());
                self.notice = Some(saved.message);
                if self.account().is_none() {
                    self.selected = None;
                }
            }
            Err(failure) => {
                self.listing = None;
                self.selected = None;
                self.notice = Some(failure.message());
            }
        }
        self.rebuild(state);
        cx.focus_first_available(vec![BACK, FILTER, REFRESH]);
    }
    fn account(&self) -> Option<&AppAccount> {
        let PluginRow::Account { app, id } = self.selected.as_ref()? else {
            return None;
        };
        self.listing
            .as_ref()?
            .accounts
            .iter()
            .find(|a| a.id == *id && a.app == *app)
    }
    fn connector(&self) -> Option<&'static apps::AppConnector> {
        let (PluginRow::App(app) | PluginRow::Account { app, .. }) = self.selected.as_ref()?;
        apps::connector(app)
    }
    fn grant(&self, index: usize) -> Option<(String, AppGrant, bool)> {
        let listing = self.listing.as_deref()?;
        let account = self.account()?;
        if !apps_ready(listing.protocol) || account.scope != CredentialScope::Global {
            return None;
        }
        let bruh = listing.bruhs.get(index)?;
        let grant = AppGrant::Token {
            entry_id: account.id.clone(),
        };
        let on = !grant_switch_on(bruh, &grant);
        if on && bruh.unavailable.is_some() {
            return None;
        }
        toggle_grant(&bruh.apps, &account.id, on, MAX_APP_GRANTS).ok()?;
        Some((bruh.agent_id.clone(), grant, on))
    }
    fn update(
        &mut self,
        change: Change,
        state: &mut State,
        host: Arc<dyn Host>,
        cx: &mut Context<Action>,
    ) {
        match change {
            Change::Saved(owner, result) => {
                if self.same(&owner) {
                    self.finish(result.as_ref(), state, cx)
                } else {
                    self.load(host, cx)
                }
            }
            Change::Loaded(owner, result) if self.loading && self.same(&owner) => {
                self.loading = false;
                match result {
                    Ok(listing) => self.listing = Some(listing),
                    Err(failure) => self.notice = Some(failure.message()),
                }
                self.rebuild(state);
                cx.focus_first_available(vec![FILTER, REFRESH]);
            }
            _ if self.loading => {}
            Change::Refresh if self.selected.is_none() => self.load(host, cx),
            _ if self.listing.is_none() => {}
            Change::Back => {
                self.notice = None;
                if self.review.is_some() || self.form.is_some() {
                    self.hide_form();
                } else {
                    self.selected = None;
                }
                self.rebuild(state);
                cx.focus_first_available(vec![BACK, LIST, FILTER]);
            }
            Change::Confirm(nonce) => {
                let Some((key, review)) = &self.review else {
                    return;
                };
                if nonce != *key {
                    return;
                }
                let operation = match review {
                    Review::Disconnect => {
                        let Some(account) = self.account() else {
                            return;
                        };
                        Operation::Disconnect(account.id.clone())
                    }
                    Review::Grant { index, on } => {
                        let Some((agent, grant, desired)) = self.grant(*index) else {
                            return;
                        };
                        if desired != *on {
                            return;
                        }
                        Operation::Grant {
                            agent,
                            grant,
                            on: desired,
                        }
                    }
                };
                self.save(operation, host, state, cx);
            }
            _ if self.review.is_some() => {}
            event if self.form.is_some() => {
                let Some(app) = self.connector() else { return };
                let account = self.account().cloned();
                let Some(listing) = self.listing.as_deref() else {
                    return;
                };
                let Some(form) = &mut self.form else { return };
                if let Change::HelpOpened(nonce, opened) = event {
                    if nonce == form.nonce && !opened {
                        self.notice=Some("Couldn’t open the token instructions. Check your browser and try again.");
                    }
                    return;
                }
                self.notice = None;
                match event {
                    Change::Token(value) => form.token = value,
                    Change::Name(value) if !form.replace => form.name = value,
                    Change::Scope if !form.replace && !listing.bruhs.is_empty() => {
                        form.agent = form.agent.is_none().then_some(0);
                        cx.focus_first_available(vec!["plugin-owner", TOKEN]);
                    }
                    Change::Agent(id) if form.agent.is_some() => {
                        if let Some(&index) = self.agent_keys.get(&id) {
                            form.agent = Some(index);
                            cx.focus(TOKEN);
                        }
                    }
                    Change::Help(nonce) if nonce == form.nonce => {
                        let Some(open) = self.help.clone() else {
                            return;
                        };
                        let owner = Arc::downgrade(&form.owner);
                        cx.latest("plugins-help", move || {
                            let opened = owner.upgrade().is_some() && open(app.token_help_url);
                            act(Change::HelpOpened(nonce, opened))
                        });
                    }
                    Change::Submit(nonce) if form.nonce == nonce => {
                        match form.request(app.id, account.as_ref(), listing) {
                            Ok(operation) => self.save(operation, host, state, cx),
                            Err(message) => {
                                self.notice = Some(message);
                                cx.focus(TOKEN);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Change::Query(query) if self.selected.is_none() => {
                self.query = query;
                self.notice = None;
                self.rebuild(state);
            }
            Change::Choose(id) if self.selected.is_none() => {
                let Some(row) = self.targets.get(&id).cloned() else {
                    return;
                };
                self.notice = None;
                self.selected = Some(row);
                self.rebuild(state);
                if self.account().is_some() {
                    cx.focus(BACK)
                } else {
                    self.show_form(false, state, cx)
                }
            }
            Change::Grant(id) => {
                let Some(&index) = self.agent_keys.get(&id) else {
                    return;
                };
                let Some((_, _, on)) = self.grant(index) else {
                    return;
                };
                self.review = Some((state.nonce(), Review::Grant { index, on }));
                cx.focus(BACK);
            }
            Change::Disconnect if self.account().is_some() => {
                self.review = Some((state.nonce(), Review::Disconnect));
                cx.focus(BACK);
            }
            Change::Test => {
                if let Some(account) = self.account() {
                    self.save(Operation::Test(account.id.clone()), host, state, cx);
                }
            }
            Change::Replace if self.account().is_some() => self.show_form(true, state, cx),
            Change::Add if self.account().is_some() => self.show_form(false, state, cx),
            _ => {}
        }
    }
    fn show_form(&mut self, replace: bool, state: &mut State, cx: &mut Context<Action>) {
        let Some(app) = self.connector() else { return };
        let fields = if replace {
            apps::replace_fields(app)
        } else {
            apps::form_fields(app)
        };
        if !matches!(fields.as_slice(),[param] if param.id=="token" && param.secret) {
            self.notice = Some("This version can only connect accounts that use a single token.");
            self.selected = None;
            return;
        }
        self.notice = None;
        self.form = Some(Form {
            owner: Arc::new(()),
            replace,
            name: String::new(),
            agent: None,
            token: SecretText::default(),
            nonce: state.nonce(),
        });
        self.rebuild(state);
        cx.focus(if replace { TOKEN } else { "plugin-name" });
    }
}
