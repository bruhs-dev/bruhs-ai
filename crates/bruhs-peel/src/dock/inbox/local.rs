use super::*;
use bruhs_models::{
    InboxAccount as Account, InboxConversation as Conversation, InboxDirectory, InboxFilter,
    InboxSource, PersonProfile, INBOX_PAGE_SIZE,
};
use std::path::PathBuf;
use store::{Catalog, Change, Submission};

mod autosave;
mod messages;
mod profile;
pub(in crate::dock) use profile::Origin;
mod store;
#[cfg(test)]
mod tests;
mod triage;
use triage::Choice;
mod view;

const BLUR: Key = "local-reply-save-on-blur";
const LOAD: Key = "local-inbox-read";
const SAVE: Key = "local-inbox-write";
const WAKE: Key = "local-inbox-wake";
const LIST: Key = "local-threads";
const NEIGHBOURS: Key = "local-neighbours";
const REPLY: Key = "local-reply";
const QUERY: Key = "local-search";
const BACK: Key = "local-back";

fn now() -> i64 {
    EpochMs::now().as_millis()
}

#[derive(Clone)]
pub(crate) enum Command {
    Local,
    Connected,
    Refresh,
    Discard,
    Loaded(Result<Arc<Catalog>, ()>),
    Finished,
    Filter(InboxFilter),
    Account(u64),
    Query(String),
    ClearSearch,
    ShowAll,
    Turn(bool),
    Open(u64),
    Import,
    Source(InboxSource),
    From(String),
    Address(String),
    Subject(String),
    Body(String),
    Create,
    Back,
    Reply(String),
    Blur(u64),
    BlurSaved(u64),
    Save,
    Log,
    More(u64),
    Read,
    Archive(u64),
    Choose(Choice, peel::ButtonBinding),
    Person,
    OpenPerson(u64),
    PersonLoaded(u64, Result<Arc<crate::dock::library::Content>, ()>),
    Link(u64),
    Ask,
    Wake,
}

fn command(cmd: Command) -> Action {
    edit(Edit::Local(cmd))
}

enum Next {
    List,
    Import,
    Connected,
    Detail(String, Option<Key>),
    Switch(String),
    Profile(Arc<PersonProfile>),
}

struct Import {
    source: InboxSource,
    sender: String,
    address: String,
    subject: String,
    body: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Menu {
    #[default]
    None,
    Actions,
    Person,
    Delete,
}

#[derive(Default)]
pub(super) struct Local {
    path: PathBuf,
    writable: bool,
    data: Arc<Catalog>,
    loading: bool,
    failed: bool,
    error: Option<&'static str>,
    pending: Option<(Arc<Submission>, Next)>,
    saving: Option<autosave::Save>,
    import: Option<Import>,
    filter: InboxFilter,
    account: Option<Account>,
    accounts: Vec<Account>,
    account_rows: Rows,
    counts: bruhs_models::InboxCounts,
    query: String,
    page: usize,
    count: usize,
    rows: Rows,
    ids: Vec<String>,
    selected: Option<String>,
    menu: Menu,
    menu_token: peel::ButtonBinding,
    more_button: peel::ButtonBinding,
    menu_anchor: Option<Rect>,
    document: Option<messages::Transcript>,
    reply: String,
    generation: u64,
    row_id: u64,
    returning: Option<Arc<Origin>>,
}

impl Local {
    pub(super) fn cancel(&self) -> Option<Action> {
        (self.import.is_some() || self.selected.is_some()).then(|| command(Command::Back))
    }

    fn begin(&mut self, path: PathBuf, writable: bool, selected: Option<String>, generation: u64) {
        self.path = path;
        self.writable = writable;
        self.selected = selected;
        self.generation = generation;
    }

    fn current(&self) -> Option<&Conversation> {
        self.data.get(self.selected.as_deref()?)
    }

    fn dirty(&self) -> bool {
        self.writable
            && self
                .current()
                .is_some_and(|row| row.draft_body() != self.reply)
    }

    fn load(&mut self, cx: &mut Context<Action>) {
        let path = self.path.clone();
        self.loading = true;
        self.failed = false;
        self.error = None;
        cx.latest(LOAD, move || command(Command::Loaded(store::load(&path))));
    }

    fn start_import(&mut self, cx: &mut Context<Action>) {
        self.import = Some(Import {
            source: InboxSource::Email,
            sender: String::new(),
            address: String::new(),
            subject: String::new(),
            body: String::new(),
        });
        self.generation += 1;
        self.error = None;
        cx.focus("local-from");
    }

    fn submit(&mut self, change: Change, next: Next, cx: &mut Context<Action>) {
        if !self.writable || self.pending.is_some() {
            return;
        }
        let job = Arc::new(Submission::new(self.path.clone(), change));
        let worker = job.clone();
        self.error = None;
        if cx.submit(SAVE, move || {
            let _ = worker.finish();
            command(Command::Finished)
        }) {
            self.menu = Menu::None;
            self.pending = Some((job, next));
        } else {
            self.error = Some("A previous save is still running. Please try again.");
        }
    }

    fn complete(&mut self, cx: &mut Context<Action>) {
        let Some((job, next)) = self.pending.take() else {
            return;
        };
        match job.finish() {
            Ok(data) => {
                self.data = data;
                self.import = None;
                self.menu = Menu::None;
                self.rebuild(cx);
                match next {
                    Next::Detail(id, restore) => {
                        self.show(&id, false, cx);
                        if let Some(key) = restore.filter(|_| self.current().is_some()) {
                            cx.focus(key);
                        }
                    }
                    Next::Switch(id) => self.show(&id, true, cx),
                    Next::List => self.back(cx),
                    Next::Import => {
                        self.back(cx);
                        self.start_import(cx);
                    }
                    Next::Connected => {
                        self.back(cx);
                        cx.emit(command(Command::Connected));
                    }
                    Next::Profile(person) => self.lookup_person(person, cx),
                }
            }
            Err(error) => {
                self.error = Some(error);
                self.menu = Menu::None;
                cx.focus(if self.import.is_some() {
                    "local-body"
                } else {
                    REPLY
                });
            }
        }
    }

    fn show(&mut self, id: &str, mark: bool, cx: &mut Context<Action>) {
        let Some(row) = self.data.get(id) else {
            self.selected = None;
            self.error = Some("Conversation not found. Showing your Inbox.");
            cx.focus(QUERY);
            return;
        };
        self.reply = row.draft_body().to_owned();
        self.document = Some(messages::Transcript::default());
        self.more_button = Default::default();
        self.menu_anchor = None;
        self.generation += 1;
        self.selected = Some(id.to_owned());
        self.menu = Menu::None;
        if mark && row.unread && self.writable {
            self.change(Command::Read, cx);
        } else {
            cx.focus(if self.writable && !self.reply.is_empty() {
                REPLY
            } else {
                BACK
            });
        }
    }

    fn back(&mut self, cx: &mut Context<Action>) {
        self.menu = Menu::None;
        self.error = None;
        self.reply.clear();
        self.document = None;
        if self.import.take().is_some() {
            if self.data.directory.is_none() {
                self.load(cx);
            }
            cx.focus("local-import");
        } else if let Some(id) = self.selected.take() {
            if let Some(i) = self.ids.iter().position(|it| it == &id) {
                cx.select(LIST, self.rows.items()[i].id);
                cx.focus(LIST);
            } else {
                cx.focus(QUERY);
            }
        }
    }

    fn change(&mut self, cmd: Command, cx: &mut Context<Action>) {
        let Some(row) = self.current() else { return };
        let mut next = row.clone();
        if self.dirty() {
            next.upsert_draft(&self.reply, now());
        }
        let restore = match cmd {
            Command::Choose(..) => Some("local-more"),
            Command::Archive(_) => Some("local-archive"),
            Command::Link(_) => Some("local-person"),
            _ => None,
        };
        let mut route = Next::Detail(row.id.clone(), restore);
        match cmd {
            Command::Back => route = Next::List,
            Command::Import => route = Next::Import,
            Command::Connected => route = Next::Connected,
            Command::OpenPerson(_) => {
                let Some(person) = self.linked_person() else {
                    return;
                };
                route = Next::Profile(Arc::new(person.clone()));
            }
            Command::Open(id) => {
                let Some(index) = self.rows.position(id) else {
                    return;
                };
                route = Next::Switch(self.ids[index].clone());
            }
            Command::Log if self.menu == Menu::None && !self.reply.trim().is_empty() => {
                if !next.send_draft(now()) {
                    return;
                }
            }
            Command::Read | Command::Choose(Choice::Read, _) => next.mark_read(row.unread),
            Command::Archive(id) if id == self.generation => next.set_archived(!row.archived),
            Command::Choose(Choice::Snooze, _) => {
                let time = now();
                next.snooze_until(
                    row.snoozed_until_ms
                        .is_none_or(|until| until <= time)
                        .then_some(time + 86_400_000),
                );
            }
            Command::Choose(Choice::Important, _) => next.toggle_label("important"),
            Command::Link(key) if self.menu == Menu::Person => {
                let Ok(i) = usize::try_from(key) else { return };
                let target = if i == 0 {
                    None
                } else {
                    let Some(person) = self.data.people.get(i - 1) else {
                        return;
                    };
                    Some(person.id.clone())
                };
                next.link_person(target);
            }
            Command::Choose(Choice::Confirm, _) if self.menu == Menu::Delete => {
                self.submit(
                    Change::Replace {
                        before: Box::new(row.clone()),
                        next: None,
                    },
                    Next::List,
                    cx,
                );
                return;
            }
            Command::Save => {}
            _ => return,
        }
        if &next == row {
            if let Next::Profile(person) = route {
                return self.lookup_person(person, cx);
            }
            self.menu = Menu::None;
            cx.focus(restore.unwrap_or(REPLY));
            return;
        }
        let change = Change::Replace {
            before: Box::new(row.clone()),
            next: Some(Box::new(next)),
        };
        self.submit(change, route, cx);
    }

    fn update(&mut self, cmd: Command, cx: &mut Context<Action>) {
        match cmd {
            Command::Finished => self.complete(cx),
            _ if self.pending.is_some() => {}
            Command::Loaded(result) if self.loading => {
                self.loading = false;
                let Ok(data) = result else {
                    self.failed = true;
                    cx.focus("local-refresh");
                    return;
                };
                self.data = data;
                self.rebuild(cx);
                if let Some(origin) = self.returning.take() {
                    self.restore_profile_source(&origin, cx);
                } else if let Some(id) = self.selected.clone() {
                    self.show(&id, true, cx);
                } else {
                    cx.focus(QUERY);
                }
            }
            _ if self.loading => {}
            Command::OpenPerson(generation)
                if generation == self.generation
                    && self.menu == Menu::None
                    && self.import.is_none() =>
            {
                self.change(cmd, cx)
            }
            Command::OpenPerson(_) => {}
            Command::Refresh if self.import.is_none() && !self.dirty() => self.load(cx),
            Command::Discard if self.error.is_some() && self.current().is_some() => {
                self.reply = self.current().expect("selected").draft_body().to_owned();
                self.menu = Menu::None;
                self.load(cx);
            }
            Command::Wake => self.rebuild(cx),
            Command::Back if self.menu != Menu::None => {
                self.close_menu(cx);
            }
            Command::Back if !self.dirty() => self.back(cx),

            _ if self.failed => {}
            _ if self.import.is_some() => {
                let form = self.import.as_mut().expect("open import");
                self.error = None;
                match cmd {
                    Command::Source(source) => form.source = source,
                    Command::From(text) => form.sender = text,
                    Command::Address(text) => form.address = text,
                    Command::Subject(text) => form.subject = text,
                    Command::Body(text) => form.body = text,
                    Command::Create => {
                        if form.sender.trim().is_empty() || form.body.trim().is_empty() {
                            self.error = Some("Enter a sender and message.");
                            cx.focus(if form.sender.trim().is_empty() {
                                "local-from"
                            } else {
                                "local-body"
                            });
                            return;
                        }
                        let row = form.conversation();
                        let next = Next::Detail(row.id.clone(), None);
                        self.submit(Change::Import(Box::new(row)), next, cx);
                    }
                    _ => {}
                }
            }
            Command::Import if self.writable && self.menu == Menu::None => {
                if self.dirty() {
                    self.change(cmd, cx);
                } else {
                    self.back(cx);
                    self.start_import(cx);
                }
            }
            Command::Connected if self.menu == Menu::None && self.dirty() => self.change(cmd, cx),
            Command::Connected | Command::Import => {}
            Command::ClearSearch if self.ids.is_empty() && self.menu == Menu::None => {
                self.browse(Command::Query(String::new()), cx);
                cx.focus(QUERY);
            }
            Command::ShowAll if self.ids.is_empty() && self.menu == Menu::None => {
                self.browse(Command::Filter(InboxFilter::All), cx);
                cx.focus(self.browse_key());
            }
            Command::Filter(_) | Command::Query(_) | Command::Account(_) | Command::Turn(_)
                if self.menu == Menu::None =>
            {
                self.browse(cmd, cx)
            }
            Command::Open(id) if self.menu == Menu::None => {
                let Some(i) = self.rows.position(id) else {
                    return;
                };
                let target = self.ids[i].clone();
                if self.selected.as_ref() == Some(&target) {
                    return;
                }
                if self.dirty() {
                    self.change(cmd, cx);
                } else {
                    self.show(&target, true, cx);
                }
            }
            Command::Open(_) => {}
            _ if self.current().is_some() => {
                if !self.writable {
                    return;
                }
                match cmd {
                    Command::Reply(body) => self.reply = body,
                    Command::Choose(choice, ref token) if *token == self.menu_token => {
                        match (self.menu, choice) {
                            (Menu::Actions, Choice::Delete) => self.open_menu(Menu::Delete, cx),
                            (Menu::Delete | Menu::Actions, Choice::Cancel) => self.close_menu(cx),
                            (Menu::Actions, Choice::Read | Choice::Snooze | Choice::Important)
                            | (Menu::Delete, Choice::Confirm) => self.change(cmd, cx),
                            _ => {}
                        }
                    }
                    Command::Choose(..) | Command::Read => {}
                    Command::More(id) if id == self.generation => self.open_menu(Menu::Actions, cx),
                    Command::Person => {
                        self.menu = Menu::Person;
                        cx.focus("local-people");
                    }
                    _ => self.change(cmd, cx),
                }
            }
            _ => {}
        }
    }

    fn browse_key(&self) -> Key {
        if self.ids.is_empty() {
            QUERY
        } else if self.selected.is_some() {
            NEIGHBOURS
        } else {
            LIST
        }
    }

    fn browse(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if self.selected.is_none() {
            self.error = None;
        }
        match cmd {
            Command::Filter(filter) => {
                self.filter = filter;
                self.page = 0;
                self.rebuild(cx);
                return;
            }
            Command::Query(text) => self.query = text,
            Command::Account(id) => {
                let Some(i) = self.account_rows.position(id) else {
                    return;
                };
                self.account = i
                    .checked_sub(usize::from(self.accounts.len() > 1))
                    .and_then(|i| self.accounts.get(i))
                    .cloned();
            }
            Command::Turn(next) => {
                self.page = if next {
                    self.page + 1
                } else {
                    self.page.saturating_sub(1)
                };
                self.rebuild_page();
                cx.focus(self.browse_key());
                return;
            }
            _ => return,
        }
        self.page = 0;
        self.rebuild_page();
    }

    fn flush(&mut self) -> Result<(), &'static str> {
        self.flush_blur()?;
        if let Some((job, _)) = &self.pending {
            job.finish()?;
        } else if self.dirty() {
            let before = self.current().expect("edited reply");
            let mut next = before.clone();
            next.upsert_draft(&self.reply, now());
            let change = Change::Replace {
                before: Box::new(before.clone()),
                next: Some(Box::new(next)),
            };
            self.data = Submission::new(self.path.clone(), change).finish()?;
        }
        Ok(())
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        if let Err(error) = self.flush() {
            eprintln!("Could not save local conversation. {error}");
        }
    }
}

impl Sidebar {
    pub(crate) fn local_writable(&self) -> bool {
        self.dock.library.writable
            && self.dock.library.available()
            && !self
                .live
                .as_ref()
                .is_some_and(|live| live.read_only_store())
    }

    pub(crate) fn inbox_available(&self) -> bool {
        self.dock.inbox.available() || self.dock.library.available()
    }

    pub(crate) fn can_import_conversation(&self) -> bool {
        self.local_writable()
            && self.dock.inbox.composer.is_none()
            && !self.dock.inbox.local.as_ref().is_some_and(|l| {
                l.pending.is_some() || l.saving.is_some() || l.dirty() || l.import.is_some()
            })
    }

    pub(crate) fn local_reply_key(
        &self,
        shortcut: peel::Shortcut,
        focus: Option<Key>,
    ) -> Option<Action> {
        if focus == Some(REPLY)
            && self.dock.page == Page::Inbox
            && shortcut.primary
            && !shortcut.shift
            && !shortcut.alt
        {
            let local = self.dock.inbox.local.as_ref()?;
            if local.writable
                && local.current().is_some()
                && local.menu == Menu::None
                && !local.busy()
            {
                return match shortcut.key {
                    peel::ShortcutKey::Enter => Some(command(Command::Log)),
                    peel::ShortcutKey::Character('s') => Some(command(Command::Save)),
                    _ => None,
                };
            }
        }
        None
    }

    pub(crate) fn start_inbox_import(&mut self, cx: &mut Context<Action>) {
        if self.can_import_conversation() {
            self.show_local(None, true, cx);
        }
    }

    pub(crate) fn open_local_record(
        &mut self,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if !self.dock.library.available()
            || self.dock.inbox.composer.is_some()
            || self.dock.inbox.local.as_ref().is_some_and(|local| {
                local.dirty()
                    || local.pending.is_some()
                    || local.saving.is_some()
                    || local.import.is_some()
            })
        {
            return Err("Finish the current Inbox edit first.".into());
        }
        self.show_local(Some(id.into()), false, cx);
        Ok(())
    }

    pub(super) fn show_local(
        &mut self,
        id: Option<String>,
        import: bool,
        cx: &mut Context<Action>,
    ) {
        let Some(path) = self.dock.library.source.clone() else {
            return;
        };
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.dock.agenda.drawer = false;
        self.details = None;
        self.compact_detail = true;
        self.dock.page = Page::Inbox;
        if let Some(local) = &mut self.dock.inbox.local {
            if local.pending.is_some()
                || local.saving.is_some()
                || local.dirty()
                || local.import.is_some()
            {
                cx.focus(if local.import.is_some() {
                    "local-from"
                } else {
                    REPLY
                });
                return;
            }
        }
        self.dock.inbox.leave(cx);
        let mut local = Local::default();
        local.begin(
            path,
            self.local_writable(),
            id,
            self.dock.inbox.compose_serial,
        );
        if import {
            local.start_import(cx);
        } else {
            local.load(cx);
        }
        self.dock.inbox.local = Some(local);
    }

    pub(super) fn local_event(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if self.dock.page != Page::Inbox {
            return;
        }
        if self.dock.inbox.local.as_ref().is_some_and(Local::triaging)
            && !matches!(
                cmd,
                Command::Choose(..)
                    | Command::Back
                    | Command::Wake
                    | Command::BlurSaved(_)
                    | Command::Finished
            )
        {
            return;
        }
        if matches!(cmd, Command::Local) && self.dock.inbox.composer.is_none() {
            self.show_local(None, false, cx);
            return;
        }
        let Some(local) = self.dock.inbox.local.as_mut() else {
            return;
        };
        if let Command::More(id) | Command::Archive(id) = cmd {
            if id != local.generation || local.menu != Menu::None {
                return;
            }
            if matches!(cmd, Command::More(_)) {
                local.menu_anchor = cx.button_anchor().or(local.menu_anchor);
            }
        }
        if local.intercept(&cmd, cx) {
            return;
        }
        let local = self.dock.inbox.local.as_ref().expect("local view");
        match cmd {
            Command::PersonLoaded(generation, result) => {
                self.received_profile(generation, result, cx)
            }
            Command::Connected
                if self.dock.inbox.available()
                    && local.menu == Menu::None
                    && !local.dirty()
                    && !local.loading
                    && local.import.is_none()
                    && local.pending.is_none() =>
            {
                self.dock.inbox.leave(cx);
                self.open_connected(cx);
            }
            Command::Connected if !self.dock.inbox.available() => {}
            Command::Ask if local.pending.is_none() && self.can_append_workspace_prompt() => {
                if let Some(row) = local.current() {
                    let prompt = bruhs_models::inbox_agent_prompt(row);
                    self.append_workspace_prompt(&prompt, cx);
                }
            }
            _ => self
                .dock
                .inbox
                .local
                .as_mut()
                .expect("local view")
                .update(cmd, cx),
        }
    }

    pub(in crate::dock) fn local_captured(&mut self, cx: &mut Context<Action>) {
        if self.dock.page == Page::Inbox {
            if let Some(local) = self.dock.inbox.local.as_mut() {
                if local.selected.is_none() && local.import.is_none() && local.pending.is_none() {
                    local.load(cx);
                }
            }
        }
    }
}

impl Inbox {
    pub(super) fn leave_local(&mut self, cx: &mut Context<Action>) {
        cx.cancel(LOAD);
        cx.cancel(WAKE);
        if let Some(mut local) = self.local.take() {
            self.compose_serial = self.compose_serial.max(local.generation) + 1;
            if let Err(error) = local.flush() {
                local.error = Some(error);
                local.pending = None;
                self.local = Some(local);
            }
        }
    }
}
