use super::*;
use bruhs_models::vault::{self as model, VaultBusy, VaultEntry, VaultListing};
use peel::SecretText;

mod accounts;
mod editor;
mod service;
pub mod sources;
#[cfg(all(test, target_os = "macos"))]
mod tests;
mod view;
pub use accounts::AccountHost;
use editor::Editor;
pub use service::{VaultHost, VaultOperation, VaultProblem, VaultReply, VaultRequest};
use VaultOperation as Op;
use VaultReply as Reply;
type ResultOfCall = Result<Reply, VaultProblem>;

const LINK: Key = "settings-vault";
const LIST: Key = "vault-list";
const QUERY: Key = "vault-search";
const NEW: Key = "vault-new";
const REFRESH: Key = "vault-refresh";
const BACK: Key = "vault-back";
const LOAD: Key = "vault-request";

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn VaultHost>>,
    pub(crate) accounts: Option<Arc<dyn AccountHost>>,
    next: u64,
    busy: VaultBusy,
    late: Option<&'static str>,
}

impl State {
    fn reserve(&mut self, len: usize) -> u64 {
        let start = self.next + 1;
        self.next = start + len as u64;
        start
    }
    fn providers(&mut self, visit: u64, request: sources::Request, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone().filter(|_| self.busy == VaultBusy::Idle) else {
            return;
        };
        let checking = matches!(request.op, sources::Operation::Check { .. });
        if cx.submit(LOAD, move || {
            let result = Reply::Providers(host.providers(&request));
            act(Change::Done(visit, Arc::new(Ok(result))))
        }) {
            self.busy = if checking {
                VaultBusy::Checking
            } else {
                VaultBusy::Changing
            };
        }
    }
    fn call(&mut self, page: &Page, op: Op, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone().filter(|_| self.busy == VaultBusy::Idle) else {
            return;
        };
        let visit = page.visit;
        let checking = matches!(op, Op::Check(_));
        let request = VaultRequest::new(op, &page.data);
        if cx.submit(LOAD, move || {
            act(Change::Done(visit, Arc::new(host.vault(&request))))
        }) {
            self.busy = if checking {
                VaultBusy::Checking
            } else {
                VaultBusy::Changing
            };
        }
    }
}

#[derive(Default)]
pub(super) struct Page {
    visit: u64,
    unavailable: bool,
    ready: bool,
    data: VaultListing,
    query: String,
    first: u64,
    selected: Option<u64>,
    delete: Option<u64>,
    editor: Option<Box<Editor>>,
    sources: Option<Box<sources::Page>>,
    accounts: accounts::Accounts,
    notice: Option<&'static str>,
    error: Option<&'static str>,
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Query(String),
    Select(u64),
    New,
    Edit(u64),
    Check(u64),
    Ask(u64),
    Delete(u64),
    Form(editor::Event),
    Sources(sources::Event),
    Accounts(accounts::Event),
    Save(u64),
    Back,
    Done(u64, Arc<ResultOfCall>),
}

fn act(change: Change) -> Action {
    edit(Edit::Vault(change))
}

impl Sidebar {
    pub(super) fn open_vault(&mut self, origin: Key, cx: &mut Context<Action>) {
        let state = &mut self.dock.vault;
        let unavailable =
            state.host.is_none() || self.live.as_ref().is_some_and(|l| l.read_only_store());
        let page = Page {
            unavailable,
            visit: state.reserve(1),
            notice: state.late.take(),
            ..Default::default()
        };
        if !unavailable {
            state.call(&page, Op::List, cx);
        }
        self.dock.settings = Settings {
            vault: Some(Box::new(page)),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        cx.focus(LINK);
    }
    pub(super) fn edit_vault(&mut self, change: Change, cx: &mut Context<Action>) {
        let state = &mut self.dock.vault;
        let page = self
            .dock
            .settings
            .vault
            .as_deref_mut()
            .filter(|p| !p.unavailable && matches!(self.dock.overlay, Overlay::Settings(_)));
        if let Change::Accounts(event) = change {
            if let Some(page) = page {
                page.accounts.update(event, state.accounts.clone(), cx);
            }
        } else if let Change::Done(visit, result) = change {
            if std::mem::take(&mut state.busy) == VaultBusy::Idle {
                return;
            }
            let notice = match &*result {
                Ok(Reply::Saved(_)) => Some(model::ENTRY_UPDATED),
                Err(problem) => Some(service::message(*problem)),
                _ => None,
            };
            if let Some(page) = page {
                if page.visit == visit {
                    page.finish(Arc::unwrap_or_clone(result), state, cx);
                } else {
                    page.notice = notice;
                    let sources = page.sources.take();
                    page.refresh(state, cx);
                    page.sources = sources;
                }
            } else {
                state.late = notice;
            }
        } else if let Some(page) = page {
            let opens_while_loading =
                !page.ready && matches!(change, Change::Sources(sources::Event::Open));
            if state.busy == VaultBusy::Idle
                || opens_while_loading
                || matches!(change, Change::Back)
            {
                page.update(change, state, cx);
            }
        }
    }
}

impl Page {
    pub(super) fn hide_form(&mut self) {
        self.sources = None;
        self.editor = None;
        self.delete = None;
    }
    pub(super) fn back(&self, state: &State) -> Option<Action> {
        let loading = self.sources.as_ref().is_some_and(|page| page.loading());
        ((state.busy == VaultBusy::Idle || loading)
            && (self.sources.is_some() || self.editor.is_some() || self.selected.is_some()))
        .then(|| act(Change::Back))
    }
    fn entry(&self, id: u64) -> Option<&VaultEntry> {
        let index = usize::try_from(id.checked_sub(self.first)?).ok()?;
        self.data.entries.get(index)
    }
    fn visible(&self) -> impl Iterator<Item = (u64, &VaultEntry)> {
        self.data
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| model::matches_search(entry, &self.data.bruhs, &self.query))
            .map(|(index, entry)| (self.first + index as u64, entry))
    }
    fn selected(&self) -> Option<&VaultEntry> {
        self.entry(self.selected?)
    }
    fn refresh(&mut self, state: &mut State, cx: &mut Context<Action>) {
        self.hide_form();
        self.selected = None;
        self.ready = false;
        self.error = None;
        self.data = VaultListing::default();
        state.call(self, Op::List, cx);
    }
    fn finish(&mut self, result: ResultOfCall, state: &mut State, cx: &mut Context<Action>) {
        self.error = None;
        match result {
            Ok(Reply::Providers(result)) => {
                if let Some(page) = self.sources.as_deref_mut() {
                    page.finish(result, state, cx);
                }
                return;
            }
            Ok(Reply::Listed(data)) => {
                self.first = state.reserve(data.entries.len());
                if data.entries.is_empty() {
                    self.query.clear();
                }
                self.data = data;
                self.ready = true;
            }
            Ok(Reply::Saved(_)) => {
                self.notice = Some(model::ENTRY_UPDATED);
                self.refresh(state, cx);
                return;
            }
            Ok(Reply::Deleted) => {
                self.notice = None;
                self.refresh(state, cx);
                return;
            }
            Ok(Reply::Checked(ok)) => {
                self.notice = Some(if ok {
                    model::CHECK_OK
                } else {
                    "This entry could not be verified."
                });
            }
            Err(problem @ (VaultProblem::Changed | VaultProblem::Uncertain)) if self.ready => {
                self.notice = Some(service::message(problem));
                self.refresh(state, cx);
                return;
            }
            Err(problem) => {
                self.error = Some(service::message(problem));
                if matches!(problem, VaultProblem::OwnerOnly | VaultProblem::OldService) {
                    self.hide_form();
                    self.selected = None;
                    self.ready = false;
                    self.data = VaultListing::default();
                }
            }
        }
        if self.sources.is_some() {
            state.providers(self.visit, sources::Request::load(), cx);
            return;
        }
        if cx.focused() != Some(SEARCH) {
            cx.focus_first_available(vec![
                "vault-keep",
                "vault-name",
                "vault-password",
                "vault-value",
                "vault-form-back",
                BACK,
                QUERY,
                NEW,
                REFRESH,
                LINK,
            ]);
        }
    }
    fn leave(&mut self, cx: &mut Context<Action>) {
        self.error = None;
        self.notice = None;
        if self.editor.as_mut().is_some_and(|editor| editor.back(cx)) {
            return;
        }
        if self.editor.take().is_some() {
            cx.focus_first_available(vec!["vault-edit", NEW, LINK]);
        } else if self.delete.take().is_some() {
            cx.focus("vault-delete");
        } else if let Some(id) = self.selected.take() {
            cx.focus(LIST);
            cx.select(LIST, id);
        }
    }
    fn update(&mut self, change: Change, state: &mut State, cx: &mut Context<Action>) {
        if let Some(page) = self.sources.as_deref_mut() {
            match change {
                Change::Back if !page.back(cx) => {
                    self.sources = None;
                    cx.focus(sources::LINK);
                }
                Change::Sources(event) => {
                    if let Some(request) = page.update(event, state, cx) {
                        state.providers(self.visit, request, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        if matches!(change, Change::Back) {
            self.leave(cx);
            return;
        }
        if let Some(id) = self.delete {
            if matches!(change,Change::Delete(nonce) if nonce==id) {
                if let Some(entry) = self.selected() {
                    state.call(self, Op::Delete(Box::new(entry.clone())), cx);
                }
            }
            return;
        }
        if let Some(editor) = &mut self.editor {
            match change {
                Change::Form(event) => {
                    self.error = None;
                    editor.update(event, &self.data, state, cx);
                }
                Change::Save(id) if editor.id == id && editor.menu.is_none() => {
                    self.error = None;
                    match editor.submit() {
                        Ok(op) => state.call(self, op, cx),
                        Err(message) => {
                            self.error = Some(message);
                            cx.focus("vault-form-back");
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        match change {
            Change::Refresh => {
                self.notice = None;
                self.refresh(state, cx);
            }
            Change::Sources(sources::Event::Open) if self.selected.is_none() => {
                self.sources = Some(Box::default());
                self.notice = None;
                self.error = None;
                state.providers(self.visit, sources::Request::load(), cx);
                if !self.ready {
                    cx.focus(sources::BACK);
                }
            }
            _ if !self.ready => {}
            Change::Query(value) if self.selected.is_none() => {
                self.query = value;
                if let Some((id, _)) = self.visible().next() {
                    cx.select(LIST, id);
                }
            }
            Change::Select(id)
                if self.selected.is_none() && self.visible().any(|(key, _)| id == key) =>
            {
                self.selected = Some(id);
                self.notice = None;
                self.error = None;
                cx.focus(BACK);
            }
            Change::New if self.selected.is_none() => {
                self.notice = None;
                self.error = None;
                self.editor = Some(Box::new(Editor::new(None, state, cx)));
            }
            Change::Edit(id) | Change::Ask(id) | Change::Check(id) if self.selected == Some(id) => {
                let Some(entry) = self.entry(id).cloned() else {
                    return;
                };
                self.notice = None;
                self.error = None;
                match change {
                    Change::Ask(_) => {
                        self.delete = Some(state.reserve(1));
                        cx.focus("vault-keep");
                    }
                    Change::Edit(_) if entry.kind.editable() => {
                        self.editor = Some(Box::new(Editor::new(Some(entry), state, cx)))
                    }
                    Change::Check(_) if model::vault_row(&entry, &self.data.bruhs).checkable => {
                        state.call(self, Op::Check(Box::new(entry)), cx)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
