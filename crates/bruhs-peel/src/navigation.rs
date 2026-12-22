use super::{
    dock::{library::Creation, Page as Workspace},
    prompts, Action, Sidebar,
};
use bruhs_models::logic::palette::{self, PaletteActionId as Command, PALETTE_ACTIONS};
use bruhs_models::workspace_bridge::LowercaseQuery;
use peel::{button, column, input, label, list_box, row, Context, Dialog, Item, Key, Rect, Rows};

mod focus;
pub(crate) use focus::AreaFocus;
mod records;
mod results;
mod servers;
mod share;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Commands,
    Scope,
    NewThread,
}

#[derive(Clone)]
pub(super) enum Event {
    Open(Page, Key),
    Query(String),
    Pick(u64, bool),
    Copy(u64, Command),
    Focus(Option<Key>, bool),
    Close,
    ServerBack,
    Records(records::Update),
    Scanned(Vec<(u16, Item)>),
    Browser(u64, bool),
    BugReport(u64, bool),
}

#[derive(Clone, Copy)]
enum Target {
    Command(Command),
    Thread(u64),
    Project(usize),
    All,
    WithoutProject,
    Scratch,
    Server(u16),
    Record(usize),
}

pub(super) struct Menu {
    page: Page,
    restore: Key,
    query: String,
    rows: Rows,
    targets: Vec<Target>,
    servers: Option<Box<servers::Picker>>,
    records: records::Records,
    board_project: Option<String>,
    share: share::Targets,
    terminal_context: (Workspace, u64, Option<usize>),
}

impl Event {
    pub(crate) fn browsing(&self, menu: Option<&Menu>) -> bool {
        match self {
            Self::Open(..) | Self::Query(_) | Self::Close | Self::Records(_) => true,
            Self::Pick(key, _) => menu.is_some_and(|menu| {
                menu.rows.position(*key).is_some_and(|index| {
                    matches!(
                        menu.targets[index],
                        Target::Command(Command::ImportThread | Command::MoveIn)
                    )
                })
            }),
            _ => false,
        }
    }
}

impl Menu {
    fn input(&self) -> Key {
        if self.page == Page::Scope {
            "scope-query"
        } else {
            "command-query"
        }
    }

    fn list(&self) -> Key {
        if self.page == Page::Scope {
            "scope-results"
        } else {
            "command-results"
        }
    }

    fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        if let Some(dialog) = self.records.dialog(bounds) {
            return dialog;
        }
        let scope = self.page == Page::Scope;
        let (title, hint) = match self.page {
            Page::Commands if self.servers.is_some() => (
                bruhs_models::logic::preview::LOCAL_SERVERS_GROUP,
                "Search by port or command",
            ),
            Page::Commands => ("Command palette", "Search commands and threads"),
            Page::Scope => ("Filter threads by project", "Search projects"),
            Page::NewThread => ("New thread", "Search projects"),
        };
        let close = Action::Navigate(Event::Close);
        let dismiss = if self.servers.is_some() {
            Action::Navigate(Event::ServerBack)
        } else {
            close.clone()
        };
        let results = if self.rows.items().is_empty() {
            label(
                "command-empty",
                if let Some(picker) = &self.servers {
                    picker.empty()
                } else if scope {
                    "No matching projects"
                } else {
                    self.records.empty()
                },
            )
        } else {
            let list = list_box(self.list(), title, self.rows.clone(), |key| {
                Action::Navigate(Event::Pick(key, false))
            })
            .wrap_navigation();
            if scope {
                list.on_extend(|key| Action::Navigate(Event::Pick(key, true)))
            } else {
                list
            }
        };
        let theme = super::appearance::theme();
        let commands = self.page == Page::Commands && self.servers.is_none();
        let (max_width, max_height) = if commands {
            (576., results::height(&self.rows))
        } else if scope {
            (360., 380.)
        } else {
            (640., 460.)
        };
        let width = (bounds.width - 24.).clamp(0., max_width);
        let height = (bounds.height - 48.).clamp(0., max_height);
        let x = if scope && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            172.
        } else {
            (bounds.width - width) / 2.
        };
        let y = if scope {
            76_f64.min((bounds.height - height).max(0.))
        } else {
            (bounds.height - height) / 2.
        };
        let mut header = Vec::new();
        if self.servers.is_some() {
            header.push(button("command-back", "Back", dismiss.clone()).width(64));
        }
        header.push(label("command-title", title));
        header.push(button("command-close", "Close", close).width(70));
        let mut contents = vec![
            row(header).height(32).center_items(),
            input(self.input(), hint, &self.query, |q| {
                Action::Navigate(Event::Query(q))
            })
            .navigates(self.list())
            .on_cancel(dismiss.clone())
            .height(32),
            results,
        ];
        if commands {
            contents.push(results::keys(self.rows.items().is_empty(), width));
        }
        if scope {
            contents.push(label("scope-hint", "Shift + Return to toggle a project").height(24));
        }
        if let Some(picker) = &self.servers {
            contents.push(label("command-server-hint", picker.hint()).height(24));
        }
        Dialog {
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
            body: column(contents)
                .padding(12)
                .background(theme.surface)
                .corner_radius(12),
            dismiss,
        }
    }
}

impl Sidebar {
    pub(super) fn scope_label(&self) -> String {
        if !cfg!(target_os = "macos") {
            return if self.scope.is_empty() {
                "Filter".into()
            } else {
                format!("Filter ({})", self.scope.len())
            };
        }
        let mut label = String::from("Filter threads by project");
        for (i, &index) in self.scope.iter().enumerate() {
            label.push_str(if i == 0 { ": " } else { ", " });
            label.push_str(&self.projects[index].name);
        }
        label
    }

    pub(super) fn navigation_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        self.menu.as_ref().map(|menu| menu.dialog(bounds))
    }

    fn terminal_context(&self) -> (Workspace, u64, Option<usize>) {
        let thread = &self.threads[&self.current];
        (self.dock.page, thread.key, thread.project)
    }

    fn menu_for(&self, page: Page, restore: Key, query: String) -> Menu {
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        let mut board_project = None;
        let mut share = share::Targets::default();
        let mut previous = None;
        let mut push = |mut row: Item, target, group: &'static str| {
            if page == Page::Commands && previous != Some(group) {
                row = row.leading(group);
                previous = Some(group);
            }
            rows.push(row);
            targets.push(target);
        };
        let needle = query.trim();
        let link = palette::thread_link_id(needle);
        if page == Page::Commands && link.is_none() {
            for action in palette::grouped_actions(needle) {
                let available = match action.action {
                    Command::NavChat
                    | Command::NavSearch
                    | Command::NavTasks
                    | Command::NewTask
                    | Command::NavCalendar
                    | Command::PlanDay
                    | Command::SmartScheduling
                    | Command::NavMeetings
                    | Command::NewMeetingNote
                    | Command::Settings
                    | Command::FocusNextArea
                    | Command::FocusPreviousArea
                    | Command::NavUsage
                    | Command::ToggleSidebar
                    | Command::NewThread => true,
                    Command::NavKnowledge | Command::NavPeople | Command::NavLife => {
                        self.dock.library.available()
                    }
                    Command::NavWorkbench => self.workbench_available(),
                    Command::NavAutomations => self.automations_available(),
                    Command::ReportBug => self.dock.about.is_some(),
                    Command::Capture => self.can_capture(),
                    Command::NavInbox => self.inbox_available(),
                    Command::ImportConversation => self.can_import_conversation(),
                    Command::ImportThread => self.can_import_thread(),
                    Command::MoveIn => self.can_move_in(),
                    Command::NewDocument | Command::NewWebClip => self.can_create_knowledge(),
                    Command::NewWhiteboard => {
                        board_project = self.new_board_project().map(str::to_owned);
                        board_project.is_some()
                    }
                    Command::NavWhiteboards => self.dock.boards.storage.is_some(),
                    Command::LocalServers => self.panel.available(),
                    Command::NavTerminal | Command::NewTerminal => self.terminal.available(),
                    Command::ToggleTerminal if self.dock.page == Workspace::Terminal => {
                        self.terminal.available()
                    }
                    _ if self.dock.page.away() => false,
                    Command::CopyThreadLink
                    | Command::CopyThreadMarkdown
                    | Command::CopyResumeCommand
                    | Command::CopyPromptLink
                    | Command::CopyPromptLinkWithContext
                    | Command::CopyPullLink
                    | Command::CopyPullNumber
                    | Command::ContinueInWorkbench
                    | Command::OpenSystemTerminal
                    | Command::OpenInEditor => share.include(self, action.action),
                    Command::ToggleTerminal => self.terminal.available(),
                    Command::TogglePanel
                    | Command::ToggleFiles
                    | Command::ToggleDiff
                    | Command::TogglePreview
                    | Command::ToggleTasks => self.panel.available(),
                    Command::SettleThread | Command::PinThread | Command::ModelSelect => true,
                    Command::StashPrompt => !self.threads[&self.current].draft.trim().is_empty(),
                    Command::OpenProject => self.can_choose_project(),
                };
                if available {
                    let key = PALETTE_ACTIONS
                        .iter()
                        .position(|a| a.id == action.id)
                        .expect("catalog entry");
                    let item =
                        Item::new(u64::try_from(key).expect("command index") * 4, action.label)
                            .detail(action.hint);
                    push(item, Target::Command(action.action), action.group);
                }
            }
        }
        if page == Page::Scope && needle.is_empty() {
            push(Item::new(3, "All projects"), Target::All, "Projects");
        }
        if page == Page::NewThread && needle.is_empty() {
            push(
                Item::new(7, "Start without a project"),
                Target::WithoutProject,
                "Projects",
            );
        }
        if page == Page::NewThread
            && self.supports_scratch()
            && (needle.is_empty() || palette::text_matches_query("New scratch chat", needle))
        {
            push(
                Item::new(11, "New scratch chat"),
                Target::Scratch,
                "Projects",
            );
        }
        if page != Page::Commands || (!needle.is_empty() && link.is_none() && self.live.is_none()) {
            let lower = needle.to_lowercase();
            for (index, project) in self.projects.iter().enumerate() {
                let matched = if page == Page::Scope {
                    project.name.to_lowercase().contains(&lower)
                } else {
                    palette::text_matches_query(
                        &format!("project {} {}", project.name, project.path),
                        needle,
                    )
                };
                if matched {
                    let key = u64::try_from(index).expect("project index") * 4 + 1;
                    let mut item = Item::new(key, project.name.as_str());
                    if !project.path.is_empty() {
                        item = item.detail(project.path.as_str());
                    }
                    if page == Page::Scope && self.scope.contains(&index) {
                        item = item.trailing("✓");
                    }
                    push(item, Target::Project(index), "Projects");
                }
            }
        }
        if page == Page::Commands && !needle.is_empty() {
            let terms: Vec<_> = needle.split_whitespace().map(LowercaseQuery::new).collect();
            let mut matchers: Vec<_> = terms.iter().map(LowercaseQuery::matcher).collect();
            let mut matches = |s: &str| matchers.iter_mut().all(|t| t.matches(s));
            let mut found = Vec::new();
            for id in self.active_ids() {
                let thread = &self.threads[id];
                let hit = if let Some(link) = link {
                    id == link
                } else {
                    matches(&thread.title) || matches(self.project_name(thread))
                };
                if hit {
                    found.push(thread);
                }
            }
            let rank = |t: &&super::Thread| (std::cmp::Reverse(t.updated_at_ms), t.key);
            if found.len() > 6 {
                found.select_nth_unstable_by_key(6, rank);
                found.truncate(6);
            }
            found.sort_unstable_by_key(rank);
            for thread in found {
                let place = self.project_label(thread);
                push(
                    Item::new(thread.key * 4 + 2, thread.title.as_str())
                        .detail(if place.is_empty() { "Chat" } else { place }),
                    Target::Thread(thread.key),
                    "Threads",
                );
            }
        }
        let rows = Rows::new(rows).expect("unique navigation targets");
        Menu {
            page,
            restore,
            query,
            rows: if page == Page::Commands {
                results::grouped(rows)
            } else {
                rows
            },
            targets,
            servers: None,
            records: Default::default(),
            board_project,
            share,
            terminal_context: self.terminal_context(),
        }
    }

    fn present(&mut self, page: Page, restore: Key, query: String, cx: &mut Context<Action>) {
        let mut menu = self.menu_for(page, restore, query);
        menu.find_records(self, cx);
        if let Some(first) = menu.rows.items().first() {
            cx.select(menu.list(), first.id);
        }
        if self.menu.is_none() {
            cx.focus(menu.input());
        }
        self.menu = Some(menu);
    }

    fn scope_changed(&mut self, cx: &mut Context<Action>) {
        self.refresh();
        if let Some(writer) = &mut self.workspace_copy {
            let paths: Option<Vec<_>> = self
                .scope
                .iter()
                .map(|&index| {
                    let path = &self.projects[index].path;
                    (!path.is_empty()).then(|| path.clone())
                })
                .collect();
            if let Some(paths) = paths {
                writer.save_scope(paths, cx);
            }
        }
    }

    pub(super) fn navigate(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Open(page, restore) => {
                cx.cancel(servers::SCAN);
                self.present(page, restore, String::new(), cx);
            }
            Event::Records(change) => self.update_records(change, cx),
            Event::ServerBack => self.back_from_servers(cx),
            Event::Scanned(entries) => {
                if let Some(menu) = &mut self.menu {
                    menu.scan_results(entries, cx);
                }
            }
            Event::Browser(key, ok) => self.browser_result(key, ok, cx),
            Event::BugReport(owner, ok) => {
                if !ok {
                    let error = "Could not open the bug report in your browser.";
                    if !self.dock.page.away() && owner == self.threads[&self.current].key {
                        self.chat_feedback(error, cx);
                    } else {
                        cx.announce(error);
                    }
                }
            }
            Event::Close => {
                if let Some(menu) = self.menu.take() {
                    cx.cancel(servers::SCAN);
                    records::cancel(cx);
                    cx.focus(menu.restore);
                }
            }
            Event::Query(query) => {
                if let Some(menu) = &mut self.menu {
                    if menu.records.reading() {
                        return;
                    }
                    if menu.servers.is_some() {
                        menu.query = query;
                        menu.filter_servers(cx);
                    } else {
                        let (page, restore) = (menu.page, menu.restore);
                        self.present(page, restore, query, cx);
                    }
                }
            }
            Event::Focus(key, backwards) => self.step_focus(key, backwards, cx),
            Event::Copy(owner, command) => {
                if !self.dock.page.away() && self.threads[&self.current].key == owner {
                    self.copy_thread(command, cx);
                }
            }
            Event::Pick(key, extend) => {
                let Some(menu) = self.menu.as_ref() else {
                    return;
                };
                if menu.records.reading() {
                    return;
                }
                let Some(index) = menu.rows.position(key) else {
                    return;
                };
                let target = menu.targets[index];
                let mut menu = self.menu.take().expect("active menu");
                if !matches!(target, Target::Record(_)) {
                    records::cancel(cx);
                    menu.records = Default::default();
                }
                match target {
                    Target::Record(index) => self.pick_record(menu, index, key, cx),
                    Target::Server(port) => {
                        self.menu = Some(menu);
                        self.open_server(key, port, cx);
                    }
                    Target::Command(Command::LocalServers) => self.show_servers(menu, key, cx),
                    Target::All => {
                        self.scope.clear();
                        self.scope_changed(cx);
                        cx.focus(menu.restore);
                    }
                    Target::Project(index) if menu.page == Page::Scope => {
                        if extend {
                            if !self.scope.remove(&index) {
                                self.scope.insert(index);
                            }
                            self.present(Page::Scope, menu.restore, menu.query, cx);
                            cx.select("scope-results", key);
                        } else {
                            self.scope.clear();
                            self.scope.insert(index);
                            cx.focus(menu.restore);
                        }
                        self.scope_changed(cx);
                    }
                    Target::Project(index) if menu.page == Page::NewThread => {
                        self.create_thread(Some(index), cx)
                    }
                    Target::Scratch => self.new_scratch(cx),
                    Target::WithoutProject => self.create_thread(None, cx),
                    Target::Project(index) => {
                        let id = u64::try_from(index).expect("project index");
                        cx.emit(Action::SetProject(Some(id)));
                    }
                    Target::Thread(key) => self.activate_thread(key, cx),
                    Target::Command(Command::NewThread)
                        if self.allows_general_chat()
                            && (self.supports_scratch() || !self.projects.is_empty()) =>
                    {
                        self.present(Page::NewThread, menu.restore, String::new(), cx)
                    }
                    Target::Command(Command::NewThread) => cx.emit(Action::NewThread {
                        inherit_project: true,
                    }),
                    Target::Command(Command::ModelSelect) => {
                        cx.emit(super::model_picker::open(false))
                    }
                    Target::Command(Command::OpenProject) => cx.emit(Action::Projects),
                    Target::Command(
                        command @ (Command::CopyThreadLink
                        | Command::CopyThreadMarkdown
                        | Command::CopyResumeCommand
                        | Command::CopyPromptLink
                        | Command::CopyPromptLinkWithContext
                        | Command::CopyPullLink
                        | Command::CopyPullNumber
                        | Command::ContinueInWorkbench
                        | Command::OpenSystemTerminal
                        | Command::OpenInEditor),
                    ) => menu.share.run(self, command, menu.restore, cx),
                    Target::Command(Command::PinThread) => {
                        cx.emit(Action::Shelf(
                            self.threads[&self.current].key,
                            super::shelf::Change::Pin,
                        ));
                        cx.focus(menu.restore);
                    }
                    Target::Command(Command::SettleThread) => {
                        cx.emit(Action::Shelf(
                            self.threads[&self.current].key,
                            super::shelf::Change::Settle,
                        ));
                        cx.focus(menu.restore);
                    }
                    Target::Command(
                        command @ (Command::TogglePanel
                        | Command::ToggleFiles
                        | Command::ToggleDiff
                        | Command::TogglePreview
                        | Command::ToggleTasks),
                    ) => {
                        use super::panel::{Event, Tool};
                        let tool = match command {
                            Command::ToggleFiles => Some(Tool::Files),
                            Command::TogglePreview => Some(Tool::Preview),
                            Command::ToggleDiff => Some(Tool::Diff),
                            Command::ToggleTasks => Some(Tool::Tasks),
                            _ => None,
                        };
                        cx.emit(Action::Panel(Event::Toggle(tool)));
                    }
                    Target::Command(
                        Command::ToggleTerminal | Command::NavTerminal | Command::NewTerminal,
                    ) if menu.terminal_context != self.terminal_context()
                        || !self.terminal.available() =>
                    {
                        cx.focus(menu.restore);
                    }
                    Target::Command(Command::ToggleTerminal) => {
                        cx.emit(Action::Terminal(super::terminal::Event::Toggle))
                    }
                    Target::Command(Command::NavTerminal) => self.open_terminal_page(false, cx),
                    Target::Command(Command::NewTerminal) if self.dock.page.away() => {
                        self.open_terminal_page(true, cx)
                    }
                    Target::Command(Command::NewTerminal) => {
                        cx.emit(Action::Terminal(super::terminal::Event::New))
                    }
                    Target::Command(Command::ToggleSidebar) => {
                        cx.emit(Action::ToggleSidebar);
                        cx.focus(self.dock.page.focus());
                    }
                    Target::Command(Command::StashPrompt) => {
                        cx.emit(Action::Prompt(prompts::Command::Stash))
                    }
                    Target::Command(Command::FocusNextArea) => {
                        self.step_focus(Some(menu.restore), false, cx)
                    }
                    Target::Command(Command::FocusPreviousArea) => {
                        self.step_focus(Some(menu.restore), true, cx)
                    }
                    Target::Command(Command::ReportBug) => {
                        cx.focus(menu.restore);
                        if let Some(about) = &self.dock.about {
                            let url = bruhs_models::logic::app_link::bug_report_url(
                                about.version,
                                std::env::consts::OS,
                            );
                            let open = about.open.clone();
                            let owner = self.threads[&self.current].key;
                            if !cx.submit("report-bug", move || {
                                Action::Navigate(Event::BugReport(owner, open(&url)))
                            }) {
                                cx.announce("Already opening the bug report.");
                            }
                        }
                    }
                    Target::Command(Command::NavWorkbench) => self.open_workbench(cx),
                    Target::Command(Command::NavAutomations) => self.open_automations(false, cx),
                    Target::Command(Command::NavSearch) => self.open_search(cx),
                    Target::Command(Command::Capture) => {
                        cx.emit(self.capture_shortcut(Some(menu.restore)))
                    }
                    Target::Command(Command::NavInbox) => self.open_inbox(cx),
                    Target::Command(Command::ImportConversation) => self.start_inbox_import(cx),
                    Target::Command(Command::ImportThread) => {
                        cx.emit(self.import_thread(Some(menu.restore)))
                    }
                    Target::Command(Command::MoveIn) => self.open_move_in(menu.restore, None, cx),
                    Target::Command(Command::NewDocument) => {
                        self.create_knowledge(Creation::Document, cx)
                    }
                    Target::Command(Command::NewWebClip) => {
                        self.create_knowledge(Creation::WebClip, cx)
                    }
                    Target::Command(Command::NewTask) => self.open_task_create(cx),
                    Target::Command(Command::NewWhiteboard) => {
                        if menu
                            .board_project
                            .as_deref()
                            .is_some_and(|project| Some(project) == self.new_board_project())
                        {
                            self.show_boards(true, cx);
                        } else {
                            cx.focus(menu.restore);
                        }
                    }
                    Target::Command(Command::NavKnowledge) => {
                        self.open_library(Workspace::Knowledge, cx)
                    }
                    Target::Command(Command::NavPeople) => self.open_library(Workspace::People, cx),
                    Target::Command(Command::NavLife) => self.open_life(cx),
                    Target::Command(Command::NavWhiteboards) => self.open_boards(cx),
                    Target::Command(Command::NavTasks) => self.show_tasks(cx),
                    Target::Command(Command::NavCalendar) => self.show_agenda(false, false, cx),
                    Target::Command(Command::SmartScheduling) => self.show_scheduling(cx),
                    Target::Command(Command::PlanDay) => self.plan_my_day(cx),
                    Target::Command(Command::NavMeetings) => self.show_agenda(true, false, cx),
                    Target::Command(Command::NewMeetingNote) => self.show_agenda(true, true, cx),
                    Target::Command(Command::NavUsage) => {
                        cx.emit(Action::Dock(super::dock::Event::Usage(menu.restore)))
                    }
                    Target::Command(Command::Settings) => {
                        cx.emit(Action::Dock(super::dock::Event::Settings(menu.restore)))
                    }
                    Target::Command(Command::NavChat) => {
                        self.activate_thread(self.threads[&self.current].key, cx)
                    }
                }
            }
        }
    }
}
