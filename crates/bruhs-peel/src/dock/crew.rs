use super::*;
use automations::AutomationHost;
use bruhs_models::{
    crew::{room::*, *},
    imports,
    reactive::*,
};
use peel::{document, TextBuffer, TextSnapshot};
use std::{collections::HashMap, sync::Arc};

mod access;
#[cfg(target_os = "macos")]
mod computer;
#[cfg(target_os = "macos")]
mod create;
mod form;
mod mentions;
pub(in crate::dock) mod prose;
mod rail;
mod record;
mod replies;
mod service;
mod view;
use form::{Form, Review};
use service::History;

pub(super) fn routine_models(
    host: &dyn AutomationHost,
    id: &str,
    project: &str,
) -> Result<Vec<String>, String> {
    service::models(host, id, project)
}

pub(super) const STOP_REVIEW: Key = "crew-stop-review";
const READ: Key = "crew-snapshot";
const HISTORY: Key = "crew-history";
const MODELS: Key = "crew-models";
const SAVE: Key = "crew-save";
const LIST: Key = "crew-list";
const WRITE: Key = "crew-write";

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    Bruh(String),
    Room(String),
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Tab {
    #[default]
    Chat,
    Memory,
    #[cfg(target_os = "macos")]
    Computer,
    Routines,
    Requests,
    Access,
}

#[derive(Clone, Copy)]
pub(crate) enum Intent {
    Send,
    Decide(bool),
    Answer(u64, usize),
    Stop,
    StopAll,
    ResumeAll,
    Save,
    Permission(access::Choice),
    DeleteRoom,
}

#[derive(Clone)]
pub(crate) enum Edit {
    #[cfg(target_os = "macos")]
    Computer(computer::Event),
    Reload,
    Loaded(Result<Arc<ReactiveSnapshot>, String>, bool),
    StopReview(u64, Result<Arc<ReactiveSnapshot>, String>),
    Select(u64),
    Earlier,
    History(Target, Result<Arc<History>, String>),
    Tab(Tab),
    Request(u64, String),
    Link(prose::Link),
    ReplyAt(usize, String),
    Next,
    Draft(String, Option<usize>),
    MoveMention(bool),
    Mention(u64),
    HideMentions,
    Review(Intent),
    #[cfg(target_os = "macos")]
    SubmitRoom(u64),
    New(bool),
    #[cfg(target_os = "macos")]
    Profile(create::Change),
    Modify,
    Models(u64, Result<Arc<Vec<String>>, String>),
    #[cfg(target_os = "macos")]
    Plugins(create::plugins::Event),
    #[cfg(target_os = "macos")]
    RetryVault,
    #[cfg(target_os = "macos")]
    VaultReady(u64, Result<Arc<bruhs_models::vault::VaultListing>, ()>),
    Name(String),
    Instructions(String),
    NextModel,
    Member(u64, Option<bool>),
    #[cfg(target_os = "macos")]
    ChooseLead(u64),
    Lead,
    Cancel,
    Discard,
    Confirm(u64),
    Saved(u64, Result<Arc<ReactiveSnapshot>, String>),
}

fn edit(change: Edit) -> Action {
    action(Event::Crew(change))
}

#[derive(Default)]
pub(crate) struct Crew {
    snapshot: Arc<ReactiveSnapshot>,
    targets: Vec<Target>,
    rows: Rows,
    portrait: Option<Arc<peel::RowMark>>,
    #[cfg(target_os = "macos")]
    computer: computer::Computer,
    #[cfg(target_os = "macos")]
    live: Box<computer::live::Live>,
    first: u64,
    #[cfg(target_os = "macos")]
    lead_cursor: u64,
    selected: Option<Target>,
    tab: Tab,
    index: usize,
    drafts: HashMap<Target, String>,
    answers: HashMap<String, String>,
    rev: u64,
    runs: Vec<ReactiveRun>,
    messages: Vec<RoomMessage>,
    cursor: Option<String>,
    detail: Option<TextSnapshot>,
    links: std::rc::Rc<[peel::TextAction<Action>]>,
    inline: Vec<OutboxItem>,
    loading: bool,
    fetching: bool,
    error: Option<String>,
    refresh_needed: bool,
    form: Option<Form>,
    review: Option<Review>,
    review_id: u64,
    mentions: mentions::Mentions,
    saving: bool,
    dialog_error: Option<String>,
}

impl Crew {
    #[cfg(target_os = "macos")]
    fn plugin_pending(&self) -> bool {
        self.form
            .as_ref()
            .and_then(|form| form.profile.as_ref())
            .is_some_and(create::Profile::saving_plugin)
    }
    fn profile_open(&self) -> bool {
        cfg!(target_os = "macos") && self.form.as_ref().is_some_and(|f| !f.room && !f.new)
    }

    pub(super) fn editing(&self) -> bool {
        self.review.is_some() || self.form.is_some()
    }
    pub(super) fn cancel(&self) -> Option<Action> {
        if self.mentions.visible() {
            return Some(edit(Edit::HideMentions));
        }
        (self.tab != Tab::Chat).then(|| edit(Edit::Tab(Tab::Chat)))
    }
    fn writable(&self) -> bool {
        !self.loading && !self.refresh_needed && crew_commands_ready(self.snapshot.protocol)
    }
    fn bruh(&self) -> Option<&BruhState> {
        let Target::Bruh(id) = self.selected.as_ref()? else {
            return None;
        };
        self.snapshot.bruhs.iter().find(|b| b.agent_id == *id)
    }
    pub(super) fn routine_agent(&self) -> Option<&ReactiveAgent> {
        (self.tab == Tab::Routines && !self.loading)
            .then(|| self.agent())
            .flatten()
    }
    pub(super) fn routines_writable(&self) -> bool {
        self.routine_agent().is_some() && self.writable()
    }
    fn agent(&self) -> Option<&ReactiveAgent> {
        let b = self.bruh()?;
        self.snapshot.agents.iter().find(|a| a.id == b.agent_id)
    }
    fn room(&self) -> Option<&Room> {
        let Target::Room(id) = self.selected.as_ref()? else {
            return None;
        };
        self.snapshot
            .rooms
            .iter()
            .find(|s| s.room.id == *id)
            .map(|s| &s.room)
    }
    fn block(&self) -> Option<&'static str> {
        if let Some(room) = self.room() {
            room_composer_block(
                rooms_ready(self.snapshot.protocol),
                rooms_reason(Some(self.snapshot.protocol)),
                room.members.len(),
            )
        } else {
            composer_block(self.bruh().map(|b| b.status))
        }
    }
    fn draft(&self) -> &str {
        match self.tab {
            Tab::Requests => self.question().and_then(|id| self.answers.get(id)),
            Tab::Chat => self.selected.as_ref().and_then(|t| self.drafts.get(t)),
            #[cfg(target_os = "macos")]
            Tab::Computer => None,
            Tab::Memory | Tab::Access | Tab::Routines => None,
        }
        .map_or("", String::as_str)
    }
    fn load(&mut self, host: Arc<dyn AutomationHost>, rail: bool, cx: &mut Context<Action>) {
        #[cfg(target_os = "macos")]
        self.reset_computer(cx);
        self.mentions.clear();
        cx.cancel(HISTORY);
        self.fetching = false;
        self.loading = true;
        self.error = None;
        self.detail = None;
        cx.latest(READ, move || {
            edit(Edit::Loaded(service::load(host.as_ref()), rail))
        });
        cx.focus("crew-refresh");
    }
    pub(super) fn saved_routine(&mut self, state: ReactiveSnapshot) -> Option<ReactiveAgent> {
        let Ok(snapshot) = service::checked(state) else {
            self.refresh_needed = true;
            self.error = Some("Refresh Crew to check this change.".into());
            return None;
        };
        self.snapshot = snapshot;
        self.first += self.targets.len() as u64 + 1;
        self.targets.clear();
        self.rows = self.rail();
        self.refresh_portrait();
        self.routine_agent().cloned()
    }
    fn install(
        &mut self,
        state: Arc<ReactiveSnapshot>,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        self.snapshot = state;
        self.refresh_needed = false;
        self.first += self.targets.len() as u64 + 1;
        self.targets.clear();
        self.rows = self.rail();
        if let Some(wanted) = &self.selected {
            if !self.targets.contains(wanted) {
                self.selected = None;
                self.error = Some("That conversation is no longer in Crew.".into());
                self.detail = None;
                cx.focus(LIST);
                return;
            }
        } else {
            self.selected = self.targets.first().cloned();
            self.tab = Tab::Chat;
        }
        self.index = 0;
        self.open_history(host, cx);
    }
    fn refresh_portrait(&mut self) {
        if cfg!(target_os = "macos") {
            self.portrait = self
                .bruh()
                .map(|b| rail::portrait(face_view(&b.look, b.status, 0, true), 48.));
        }
    }
    fn open_history(&mut self, host: Arc<dyn AutomationHost>, cx: &mut Context<Action>) {
        self.mentions.clear();
        cx.cancel(HISTORY);
        self.rev += 1;
        self.error = None;
        self.cursor = None;
        self.messages.clear();
        self.runs.clear();
        self.refresh_portrait();
        if let Some(agent) = self.agent() {
            let id = &agent.id;
            self.runs = self
                .snapshot
                .runs
                .iter()
                .filter(|r| r.agent_id == *id)
                .cloned()
                .collect();
        }
        self.render_record();
        #[cfg(target_os = "macos")]
        if self.tab == Tab::Computer {
            self.show_computer(host.clone(), cx);
        } else {
            self.reset_computer(cx);
        }
        self.fetch(host, cx);
        if let Some(i) = self
            .targets
            .iter()
            .position(|t| Some(t) == self.selected.as_ref())
        {
            cx.select(LIST, self.first + i as u64);
        }
        self.focus(cx);
    }
    /// Leave focus on a control the user reached during a load. One which the
    /// loaded page no longer shows gives way to the page's own.
    fn stay(&self, key: Key, rail: bool, cx: &mut Context<Action>) {
        let landing = if rail && !self.targets.is_empty() {
            LIST
        } else {
            self.focus_key()
        };
        cx.focus_first_available(vec![key, landing, "crew-refresh"]);
    }
    fn focus_rail(&self, cx: &mut Context<Action>) {
        if self.targets.is_empty() {
            cx.focus(if self.writable() {
                "crew-new-bruh"
            } else {
                "crew-refresh"
            });
        } else {
            cx.select(LIST, self.first);
            cx.focus(LIST);
        }
    }
    fn focus(&self, cx: &mut Context<Action>) {
        cx.focus(self.focus_key());
    }
    fn focus_key(&self) -> Key {
        match self.tab {
            #[cfg(target_os = "macos")]
            Tab::Computer => "crew-computer-tab",
            Tab::Memory => "crew-memory",
            Tab::Routines => "crew-routines",
            Tab::Access => "crew-access",
            Tab::Requests => "crew-requests",
            Tab::Chat if self.selected.is_none() => "crew-new-bruh",
            Tab::Chat if self.writable() && self.block().is_none() => WRITE,
            _ => "crew-refresh",
        }
    }
    fn fetch(&mut self, host: Arc<dyn AutomationHost>, cx: &mut Context<Action>) {
        let Some(target) = self.selected.clone() else {
            return;
        };
        let cursor = self.cursor.clone();
        self.fetching = true;
        cx.latest(HISTORY, move || {
            let result = service::history(host.as_ref(), &target, cursor.as_deref()).map(Arc::new);
            edit(Edit::History(target, result))
        });
    }
    fn switch(&mut self, tab: Tab, index: usize, cx: &mut Context<Action>) {
        #[cfg(target_os = "macos")]
        self.reset_computer(cx);
        self.tab = tab;
        self.index = index;
        self.rev += 1;
        self.render_record();
        self.focus(cx);
    }
}

impl Sidebar {
    #[cfg(target_os = "macos")]
    pub(super) fn leave_profile(&mut self, cx: &mut Context<Action>) -> bool {
        let page = &mut self.dock.crew;
        if !page.profile_open() {
            return true;
        }
        if page.review.is_some()
            || page.saving
            || page.plugin_pending()
            || page.form.as_ref().is_some_and(|form| form.discarding)
        {
            return false;
        }
        if page.form.as_ref().is_some_and(|form| form.dirty) {
            if let Some(host) = self.dock.automations.host.clone() {
                page.modal_event(Edit::Cancel, host, cx);
            }
            return false;
        }
        page.close(cx);
        true
    }
    pub(crate) fn crew_available(&self) -> bool {
        self.dock.automations.host.is_some()
    }
    pub(crate) fn open_bruh(&mut self, id: String, cx: &mut Context<Action>) {
        self.show_crew(Some(Target::Bruh(id)), Tab::Memory, false, cx);
    }
    pub(super) fn switch_agents(&mut self, page: Page, cx: &mut Context<Action>) {
        if self.dock.open() || !self.crew_available() || !cfg!(target_os = "macos") {
            return;
        }
        match (self.dock.page, page) {
            (Page::Crew, Page::Automations) => {
                cx.cancel(READ);
                cx.cancel(HISTORY);
                self.open_automations(false, cx);
            }
            (Page::Automations, Page::Crew) => self.focus_crew(cx),
            _ => {}
        }
    }
    pub(super) fn open_crew(&mut self, cx: &mut Context<Action>) {
        let prior = if cfg!(target_os = "macos") {
            None
        } else {
            self.dock.crew.selected.clone()
        };
        self.show_crew(prior, Tab::Chat, false, cx);
    }
    pub(super) fn focus_crew(&mut self, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") {
            self.open_crew(cx);
        } else if self.dock.page == Page::Crew {
            self.dock.crew.focus_rail(cx);
        } else {
            self.show_crew(None, Tab::Chat, true, cx);
        }
    }
    fn show_crew(
        &mut self,
        target: Option<Target>,
        tab: Tab,
        rail: bool,
        cx: &mut Context<Action>,
    ) {
        if self.dock.open() {
            return;
        }
        let Some(host) = self.dock.automations.host.clone() else {
            return;
        };
        self.enter_crew(cx);
        self.dock.crew.selected = target;
        self.dock.crew.tab = tab;
        self.dock.crew.load(host, rail, cx);
    }
    fn enter_crew(&mut self, cx: &mut Context<Action>) {
        if self.dock.page == Page::Automations {
            cx.cancel(automations::READ);
            cx.cancel(automations::HISTORY);
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        self.dock.page = Page::Crew;
    }
    pub(super) fn can_review_stop(&self) -> bool {
        self.can_change_automations()
            && (self.dock.page != Page::Crew
                || (self.dock.crew.writable() && !self.dock.crew.snapshot.bruhs.is_empty()))
    }
    pub(super) fn review_crew_stop(&mut self, owner: u64, cx: &mut Context<Action>) {
        if !self.can_review_stop() {
            return;
        }
        if self.dock.page == Page::Crew {
            self.dock.crew.prepare(Intent::StopAll, cx);
        } else if let Some(host) = self.dock.automations.host.clone() {
            cx.latest(STOP_REVIEW, move || {
                edit(Edit::StopReview(owner, service::load(host.as_ref())))
            });
        }
    }
    pub(super) fn crew_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        if let Edit::StopReview(owner, result) = event {
            if owner != self.threads[&self.current].key
                || self.dock.open()
                || self.menu.is_some()
                || self.picker.is_some()
                || !self.can_change_automations()
            {
                return;
            }
            match result {
                Ok(state) if state.bruhs.is_empty() => cx.announce("No active Crew members."),
                Ok(state) if crew_commands_ready(state.protocol) => {
                    let Some(host) = self.dock.automations.host.clone() else {
                        return;
                    };
                    cx.cancel(READ);
                    self.enter_crew(cx);
                    let crew = &mut self.dock.crew;
                    crew.tab = Tab::Chat;
                    crew.loading = false;
                    crew.install(state, host, cx);
                    crew.prepare(Intent::StopAll, cx);
                }
                Ok(_) => {
                    self.chat_feedback("Cannot stop Crew with this version of the service.", cx)
                }
                Err(error) => self.chat_feedback(&error, cx),
            }
            return;
        }
        if self.dock.page != Page::Crew {
            return;
        }
        let Some(host) = self.dock.automations.host.clone() else {
            return;
        };
        let writable = self.can_change_automations() && self.dock.crew.writable();
        let project = project_folder(&self.threads[&self.current]).map(str::to_owned);
        if self.dock.automations.editing() {
            return;
        }
        let page = &mut self.dock.crew;
        #[cfg(target_os = "macos")]
        if let Edit::Computer(message) = event {
            if !page.loading {
                page.computer_event(message, host, writable && !page.editing(), cx);
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if let Edit::Plugins(message) = event {
            if writable || matches!(message, create::plugins::Event::Saved(..)) {
                page.plugins_event(message, host, cx);
            }
            return;
        }
        #[cfg(target_os = "macos")]
        if page.plugin_pending()
            && matches!(
                event,
                Edit::Cancel
                    | Edit::Review(_)
                    | Edit::Select(_)
                    | Edit::Tab(_)
                    | Edit::New(_)
                    | Edit::Reload
            )
        {
            cx.announce("Saving plugin access.");
            return;
        }
        #[cfg(target_os = "macos")]
        if page.profile_open()
            && page.review.is_none()
            && !page.saving
            && matches!(
                event,
                Edit::Tab(_) | Edit::Select(_) | Edit::Reload | Edit::New(_)
            )
        {
            if page.form.as_ref().is_some_and(|form| form.dirty) {
                page.modal_event(Edit::Cancel, host, cx);
                return;
            }
            page.close(cx);
        }
        if page.editing() && !matches!(event, Edit::History(..)) {
            if writable || matches!(event, Edit::Cancel | Edit::Discard | Edit::Saved(..)) {
                page.modal_event(event, host, cx);
            }
            return;
        }
        match event {
            Edit::Loaded(result, rail) if page.loading => {
                page.loading = false;
                let moved = cx.focused().filter(|key| *key != "crew-refresh");
                match result {
                    Ok(snapshot) => {
                        page.install(snapshot, host, cx);
                        if page.routine_agent().is_some() {
                            self.open_routines(cx);
                        } else if rail {
                            page.focus_rail(cx);
                        }
                    }
                    Err(error) => {
                        page.error = Some(error);
                        page.refresh_needed = true;
                        page.snapshot = Arc::default();
                        page.rows = Rows::default();
                        page.first += page.targets.len() as u64 + 1;
                        page.targets.clear();
                    }
                }
                if let Some(key) = moved {
                    self.dock.crew.stay(key, rail, cx);
                }
            }
            _ if page.loading => {}
            Edit::Reload => page.load(host, false, cx),
            Edit::Select(key) => {
                if let Some(target) = key
                    .checked_sub(page.first)
                    .and_then(|n| page.targets.get(usize::try_from(n).ok()?))
                {
                    page.selected = Some(target.clone());
                    page.tab = Tab::Chat;
                    page.index = 0;
                    page.open_history(host, cx);
                }
            }
            Edit::Earlier if page.cursor.is_some() && !page.fetching => page.fetch(host, cx),
            Edit::History(target, result)
                if page.fetching && page.selected.as_ref() == Some(&target) =>
            {
                page.fetching = false;
                match result {
                    Ok(data) => {
                        page.error = None;
                        page.cursor = data.cursor.clone();
                        let history = Arc::unwrap_or_clone(data);
                        merge_runs(&mut page.runs, history.runs);
                        merge_messages(&mut page.messages, history.messages);
                        page.render_record();
                    }
                    Err(e) => page.error = Some(e),
                }
            }
            #[cfg(target_os = "macos")]
            Edit::Tab(Tab::Computer) if page.agent().is_some() => {
                page.switch(Tab::Computer, 0, cx);
                page.show_computer(host, cx);
            }

            Edit::Tab(Tab::Routines) if cfg!(target_os = "macos") && page.agent().is_some() => {
                page.switch(Tab::Routines, 0, cx);
                self.open_routines(cx);
            }
            Edit::Tab(tab) if page.bruh().is_some() => page.switch(tab, 0, cx),
            Edit::Next if page.count() > 1 => {
                page.switch(page.tab, (page.index + 1) % page.count(), cx)
            }
            _ if !writable => {}
            Edit::Link(event) => page.follow(event, self.panel.service.clone(), cx),
            Edit::Request(rev, id) if page.tab == Tab::Chat && page.rev == rev => {
                let index = page.requests().iter().position(|r| {
                    matches!(r, record::Request::Item(item) if item.id == id && item.kind == OutboxKind::Ask)
                });
                if let Some(index) = index {
                    page.switch(Tab::Requests, index, cx);
                    if page.question().is_some() {
                        cx.focus(WRITE);
                    } else {
                        cx.focus("crew-decline");
                    }
                }
            }
            Edit::ReplyAt(slot, value) if page.tab == Tab::Chat => {
                if let Some(item) = page.inline.get(slot) {
                    page.answers.insert(item.id.clone(), value);
                }
            }
            Edit::Draft(value, caret) => {
                if let Some(question) = page.question() {
                    page.answers.insert(question.to_owned(), value);
                } else if let Some(target) = page
                    .selected
                    .clone()
                    .filter(|_| page.tab == Tab::Chat && page.block().is_none())
                {
                    page.drafts.insert(target, value);
                    page.suggest(caret);
                }
            }
            Edit::MoveMention(down) => page.mentions.move_by(down, cx),
            Edit::Mention(id) if page.tab == Tab::Chat && page.block().is_none() => {
                page.mention(id, cx)
            }
            Edit::HideMentions if page.mentions.visible() => page.mentions.clear(),
            Edit::Review(intent) => page.prepare(intent, cx),
            #[cfg(target_os = "macos")]
            Edit::New(false) => {
                page.begin(false, true, None, host, cx);
                if let Some(form) = page.form.as_mut() {
                    let roles = self
                        .live
                        .as_ref()
                        .map(|live| live.roles.book.resolved(""))
                        .unwrap_or_default();
                    form.profile = Some(create::Profile::new(roles));
                }
            }
            Edit::New(room) => page.begin(room, true, project, host, cx),
            Edit::Modify if page.selected.is_some() => {
                #[cfg(target_os = "macos")]
                if page.tab == Tab::Computer {
                    page.switch(Tab::Chat, 0, cx);
                }
                page.begin(page.room().is_some(), false, project, host, cx)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(target_os = "macos")]
impl Dock {
    pub(crate) fn profile_escape(&self) -> Option<Action> {
        (self.page == Page::Crew
            && self.crew.profile_open()
            && self.crew.review.is_none()
            && !self.crew.form.as_ref().is_some_and(|f| f.discarding))
        .then(|| edit(Edit::Cancel))
    }
    pub(crate) fn computer_key(
        &self,
        key: peel::Shortcut,
        focus: Option<peel::ShortcutFocus>,
    ) -> Option<Action> {
        if self.page != Page::Crew {
            return None;
        }
        self.crew.live_shortcut(key, focus)
    }
}
