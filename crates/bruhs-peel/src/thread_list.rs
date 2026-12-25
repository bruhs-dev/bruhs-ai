use super::*;

mod hover;
pub(crate) mod moves;
mod title;

const DANGER: &[peel::Key] = &["delete-thread"];
const ROLE_MAX: u16 = 96;
const WORKING: &str = "Working";

impl Sidebar {
    pub(super) fn fixture() -> Self {
        let ids: Vec<_> = (0..512).map(|n| format!("thread-{n}")).collect();
        let reply = snapshot::StoredMessage::sample("Saved question: café, 日本語 and 👩🏽‍💻.\n\n### Saved response\n\nA short saved result with **Markdown**, café and 日本語.");
        Self::new(
            ids.iter().enumerate().map(|(index, id)| {
                (
                    SidebarFacts {
                        id,
                        updated_at_ms: NOW,
                        idle_settle_after_ms: None,
                        pinned: index.is_multiple_of(4),
                        settled: index % 4 == 1,
                        pin_rank: None,
                        active_rank: None,
                        snoozed_until_ms: (index % 4 == 2).then_some(4_100_000_000_000),
                        working: false,
                        needs_you: false,
                        active: index == 0,
                        unread: false,
                    },
                    String::new(),
                    format!("Saved thread {index}: café 👩🏽‍💻"),
                    snapshot::History::recovered(vec![reply.clone()], String::new()),
                )
            }),
            Vec::new(),
            EpochMs::saturating_from_i64(NOW),
            true,
            FoldOpen {
                working: true,
                snoozed: true,
                settled: true,
            },
        )
    }

    pub(super) fn new<'a>(
        entries: impl IntoIterator<Item = (SidebarFacts<'a>, String, String, snapshot::History)>,
        recent_projects: Vec<projects::Project>,
        now: EpochMs,
        working_section: bool,
        folds: FoldOpen,
    ) -> Self {
        let mut model =
            Self::collect_threads(entries, recent_projects, now, working_section, folds);
        model.refresh_shelves();
        model
    }

    pub(super) fn collect_threads<'a>(
        entries: impl IntoIterator<Item = (SidebarFacts<'a>, String, String, snapshot::History)>,
        recent_projects: Vec<projects::Project>,
        now: EpochMs,
        working_section: bool,
        folds: FoldOpen,
    ) -> Self {
        let mut ids = Vec::new();
        let mut threads = HashMap::new();
        let mut current = None;
        let mut projects = Vec::new();
        let mut project_indices = HashMap::new();
        let mut register = |location: projects::Project| {
            let key = if location.path.is_empty() {
                (false, location.name.clone())
            } else {
                (true, location.path.clone())
            };
            *project_indices.entry(key).or_insert_with(|| {
                projects.push(location);
                projects.len() - 1
            })
        };
        for project in recent_projects {
            if !project.name.trim().is_empty() {
                register(project);
            }
        }
        for (key, (info, project, title, reply)) in (0u64..).zip(entries) {
            let project = (!project.is_empty()).then(|| {
                let location = projects::Project {
                    name: project,
                    path: reply.settings_path().to_owned(),
                };
                register(location)
            });
            ids.push(info.id.to_owned());
            let thread = Thread {
                key,
                parent: None,
                title,
                project,
                shelf: info.into(),
                updated_at_ms: info.updated_at_ms,
                draft: String::new(),
                chips: Vec::new(),
                files: Default::default(),
                reply,
                model: Default::default(),
                access: bruhs_models::thread_link::ThreadAccess::Off,
                access_override: None,
            };
            assert!(
                threads.insert(info.id.to_owned(), thread).is_none(),
                "duplicate thread"
            );
            if info.active && current.is_none() {
                current = Some(info.id.to_owned());
            }
        }
        Self {
            alerts: Default::default(),
            appearance: Default::default(),
            dock: Default::default(),
            live: None,
            terminal: Default::default(),
            panel: Default::default(),
            models: Default::default(),
            languages: Default::default(),
            mentions: Default::default(),
            slash: Default::default(),
            prompts: prompts::Prompts::default(),
            workspace_copy: None,
            projects,
            project_marks: Default::default(),
            picker: None,
            menu: None,
            area_focus: Default::default(),
            details: None,
            layout: Default::default(),
            task_linked: Default::default(),
            unread: Default::default(),
            task_threads: Default::default(),
            resources: Default::default(),
            scope: Default::default(),
            keybindings: dock::keyboard::Shortcuts::new(keybindings::default_keybindings()),
            current: current
                .or_else(|| ids.first().cloned())
                .expect("trial needs a thread"),
            archive: Default::default(),
            ids,
            threads,
            groups: Default::default(),
            working_section,
            undo_shelf: None,
            titles: Default::default(),
            trust: Default::default(),
            thread_waits: Default::default(),
            snooze: Default::default(),
            rename: None,
            rename_in_header: false,
            now,
            folds,
            folders: Default::default(),
            query: String::new(),
            #[cfg(feature = "live-components")]
            preview_components: None,
            title_inset: 0,
            rows: Rows::default(),
            unfiltered: None,
            visible: true,
            compact_detail: false,
        }
    }

    pub(super) fn id(&self, key: u64) -> &str {
        &self.ids[usize::try_from(key).expect("thread index")]
    }

    pub(super) fn new_thread(&mut self, inherit_project: bool, cx: &mut Context<Action>) {
        if inherit_project && self.threads[&self.current].is_scratch() {
            self.new_scratch(cx);
            return;
        }
        let project = if inherit_project {
            self.threads[&self.current].project
        } else if self.scope.len() == 1 {
            self.scope.first().copied()
        } else if !self.allows_general_chat() {
            self.threads[&self.current].project
        } else if self.supports_scratch() || self.projects.iter().any(|p| !p.path.is_empty()) {
            self.navigate(
                navigation::Event::Open(navigation::Page::NewThread, "new"),
                cx,
            );
            return;
        } else {
            None
        };
        self.create_thread(project, cx);
    }

    pub(super) fn create_thread(&mut self, project: Option<usize>, cx: &mut Context<Action>) {
        self.start_thread(project, ThreadStart::New, cx);
    }

    pub(super) fn start_thread(
        &mut self,
        project: Option<usize>,
        start: ThreadStart,
        cx: &mut Context<Action>,
    ) {
        let key = self.insert_thread(project, start, self.models.initial.clone(), cx);
        self.query.clear();
        self.refresh();
        self.activate_thread(key, cx);
    }

    pub(super) fn insert_thread(
        &mut self,
        project: Option<usize>,
        start: ThreadStart,
        model: model_picker::Selection,
        cx: &mut Context<Action>,
    ) -> u64 {
        let key = u64::try_from(self.ids.len()).expect("thread count fits a key");
        let mut id = if let ThreadStart::Scratch { id, .. } = &start {
            id.clone()
        } else if self.live.is_some() || self.workspace_copy.is_some() {
            bruhs_models::Uuid::new_v4().to_string()
        } else {
            format!("local-{key}")
        };
        while self.threads.contains_key(&id) || self.archive.threads.contains_key(&id) {
            id.push('-');
        }
        let now = self
            .threads
            .values()
            .map(|t| t.updated_at_ms)
            .max()
            .unwrap_or(self.now.as_millis())
            .max(EpochMs::now().as_millis());
        let mut reply: snapshot::History = TextBuffer::default().snapshot().into();
        match &start {
            ThreadStart::Scratch { path, .. } => reply.place_on(path.clone(), None),
            ThreadStart::SideChat(id) => reply.inherit_placement(&self.threads[id].reply),
            ThreadStart::Fork => reply.inherit_placement(&self.threads[&self.current].reply),
            ThreadStart::New | ThreadStart::Placeholder => {
                reply.set_project_path(self.working_directory(project))
            }
        }
        let mut thread = Thread {
            key,
            parent: None,
            title: "New thread".into(),
            shelf: Default::default(),
            project,
            updated_at_ms: now.saturating_add(1),
            draft: String::new(),
            chips: Vec::new(),
            files: Default::default(),
            reply,
            model,
            access: bruhs_models::thread_link::ThreadAccess::Off,
            access_override: self.project_default_access(project),
        };
        if let ThreadStart::SideChat(parent) = &start {
            self.layout.link(&mut thread, Some(parent.clone()));
            if let Some(live) = &mut self.live {
                live.inherit_context(&self.threads[parent], key);
            }
        }
        assert!(self.threads.insert(id.clone(), thread).is_none());
        if !matches!(start, ThreadStart::Placeholder | ThreadStart::Fork) {
            self.save_new_thread(&id, cx);
        }
        self.ids.push(id.clone());
        self.groups.active.insert(0, id);
        key
    }

    pub(super) fn activate_thread(&mut self, key: u64, cx: &mut Context<Action>) {
        self.dock.page = dock::Page::Chat;
        cx.cancel(chat::QUESTION_ADVANCE);
        self.prompts.close();
        self.picker = None;
        self.details = None;
        let next = self.id(key).to_owned();
        let read = self.unread.remove(&next);
        if read {
            self.regroup();
        }
        let unfolded = self.open_fold_for(&next, cx);
        let previous = std::mem::replace(&mut self.current, next);
        if previous != self.current {
            if let Some(live) = &self.live {
                live.kiro.forget();
            }
        }
        if previous != self.current || unfolded || read {
            self.refresh();
        }
        self.alerts.opened(&self.current);
        self.panel_project_changed(cx);
        self.compact_detail = true;
        cx.select_in_place("threads", key);
        self.check_account(cx);
        cx.focus("draft");
    }

    pub(super) fn save_rename(&mut self, restore_focus: bool, cx: &mut Context<Action>) {
        let Some((key, draft)) = self.rename.take() else {
            return;
        };
        let header = std::mem::take(&mut self.rename_in_header);
        if restore_focus && header {
            cx.focus("draft");
        } else if restore_focus {
            cx.focus("threads");
            cx.select("threads", key);
        }
        let id = self.id(key).to_owned();
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        if let Some(title) = bruhs_models::logic::text::resolve_rename(&draft, &thread.title) {
            if let Some(writer) = &mut self.workspace_copy {
                writer.save_title(key, &id, &title, cx);
            }
            thread.title = title;
            if self.layout.inline {
                self.details = None;
            }
            self.refresh();
            self.schedule_checkpoint(cx, false);
        }
    }

    pub(super) fn filter(&mut self, query: String) {
        let was_empty = self.query.trim().is_empty();
        self.query = query;
        if self.query.trim().is_empty() {
            if was_empty {
                return;
            }
            if let Some(rows) = self.unfiltered.take() {
                self.rows = rows;
                return;
            }
        } else if was_empty {
            self.unfiltered = Some(self.rows.clone());
        }
        self.rebuild_rows();
    }

    pub(super) fn refresh(&mut self) {
        self.unfiltered = None;
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        self.project_marks.prepare(&self.projects);
        self.register_folders();
        let checkouts = self.dock.board.checkouts();
        let entries = if self.query.trim().is_empty() {
            self.shelved_entries()
        } else {
            let mut matches: Vec<_> = self
                .active_ids()
                .filter(|id| {
                    let t = &self.threads[*id];
                    let name = checkouts
                        .titles
                        .get(t.reply.settings_path())
                        .filter(|_| t.project.is_some())
                        .map_or_else(|| self.project_label(t), String::as_str);
                    thread_matches(name, &t.title, &self.query) && self.in_sidebar_scope(t)
                })
                .collect();
            matches.sort_by_key(|id| std::cmp::Reverse(self.threads[*id].updated_at_ms));
            self.folder_entries(matches.into_iter())
        };
        let now = self.now;
        static FOLDER: std::sync::LazyLock<peel::SvgIcon> =
            std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::FOLDER, ""));
        static BRANCH: std::sync::LazyLock<peel::SvgIcon> =
            std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::GIT_BRANCH, ""));
        static PIN: std::sync::LazyLock<peel::SvgIcon> =
            std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::PIN, "Pinned"));
        let (folder, pin) = (&*FOLDER, &*PIN);
        static QUICK: std::sync::LazyLock<[peel::RowAction; 2]> = std::sync::LazyLock::new(|| {
            [
                peel::RowAction {
                    key: "snooze",
                    width: 24,
                    icon: appearance::icon(bruhs_ui::icons::CLOCK, "").bytes,
                    caption: false,
                },
                peel::RowAction {
                    key: "settle",
                    width: SETTLE_WIDTH,
                    icon: appearance::icon(bruhs_ui::icons::CHECK, "").bytes,
                    caption: true,
                },
            ]
        });
        let quick: std::sync::Arc<[peel::RowAction]> = std::sync::Arc::new(*QUICK);
        let mut menus = shelf::Menus::default();
        let current = self.current.as_str();
        let role_ink = Rgb::from_hex(appearance::prose().palette.text[3]);
        let rows = Rows::new(entries.iter().map(|entry| {
            let id = match entry {
                folds::Entry::Thread(id) | folds::Entry::Grouped(id) => *id,
                folds::Entry::Folder {
                    key,
                    label,
                    checkout,
                    count,
                    open,
                } => {
                    let header = Item::new(*key, label.as_str());
                    return match self.project_marks.folder(checkout) {
                        Some(mark) => header.detail_mark(mark, None),
                        None => header.detail_icons(folder, None),
                    }
                    .trailing(count.to_string())
                    .check_label(format!("{label}, {count} threads"))
                    .tooltip(*checkout)
                    .disclosure(*open);
                }
                folds::Entry::Header(shelf, count, open) => {
                    return folds::header(*shelf, *count, *open);
                }
            };
            let t = &self.threads[id];
            let open = id == current;
            let live = self.live.as_ref();
            let role = live.filter(|live| live.has_role(t.key));
            let grouped = matches!(entry, folds::Entry::Grouped(_));
            let show_model = if grouped {
                self.folders.two_lines
            } else {
                role.is_some()
                    || t.reply.handoff.is_some()
                    || (open && (t.reply.branch().is_some() || t.reply.has_messages()))
            };
            let model = show_model.then(|| hover::model(t));
            let footer = model.map(|id| {
                let label = bruhs_models::agent::model_label(id);
                let compact = label.strip_prefix("Claude ").unwrap_or(&label).to_owned();
                (
                    compact,
                    model_picker::provider_mark(bruhs_models::agent::AgentProvider::for_model(id)),
                )
            });
            let status = self.card_status(id);
            let item =
                Item::new(t.key, t.title.as_str()).emphasized(open || self.unread.contains(id));
            let item = if grouped {
                item
            } else {
                let project = t.project.map_or(t.projectless_label(), |i| {
                    checkouts
                        .titles
                        .get(&self.projects[i].path)
                        .map_or(self.projects[i].name.as_str(), String::as_str)
                });
                let item = item.detail(project);
                let badge = t.shelf.pinned.then_some(pin);
                match t.project.and_then(|i| self.project_marks.at(i)) {
                    Some(mark) => item.detail_mark(mark, badge),
                    None => item.detail_icons(folder, badge),
                }
            };
            let item = match t.reply.branch_label() {
                Some(branch) if show_model => item.footer_lead(branch),
                Some(branch) if !grouped => item.detail_end(branch, Some(&BRANCH), 55),
                _ => item,
            };
            let item = item
                .context_menu(menus.for_thread(self, id))
                .disable_commands(if self.titles.pending(id) {
                    &["regenerate-title"][..]
                } else {
                    &[]
                })
                .actions(if !grouped && self.quick_actions(id) {
                    quick.clone()
                } else {
                    std::sync::Arc::from([])
                });
            let item = match status {
                Some((color, name)) => item.status(color, name).pulsing(name == WORKING),
                None => item.trailing(format_relative_ms(
                    EpochMs::saturating_from_i64(t.updated_at_ms),
                    now,
                    RelativeTimeStyle::Compact,
                )),
            };
            let role = role.and_then(|live| live.resolved_role_name(t.key));
            let number = if grouped && footer.is_some() {
                self.panel
                    .lifecycle
                    .as_ref()
                    .and_then(|state| state.number(id, t))
            } else {
                None
            };
            match footer {
                Some((text, mark)) => item
                    .footer(text, Some(mark))
                    .footer_tag_with_suffix(
                        role.unwrap_or_default(),
                        Some(role_ink),
                        ROLE_MAX,
                        number.map(|n| format!("#{n}").into()),
                    )
                    .footer_max(MODEL_LINE_MAX),
                None => item,
            }
        }))
        .expect("each thread belongs to exactly one shelf")
        .with_hover_delay(std::time::Duration::from_millis(450))
        .with_actions(appearance::thread_actions())
        .with_danger(appearance::danger_menu(), DANGER)
        .with_disclosure_style(folds::style())
        .with_title_font(appearance::medium());
        self.rows = rows;
    }

    pub(super) fn drafted(&self) -> Option<(u64, bool)> {
        let thread = self.threads.get(&self.current)?;
        Some((thread.key, thread.draft.is_empty()))
    }

    fn card_status(&self, id: &str) -> Option<(Rgb, &'static str)> {
        use bruhs_ui::tokens::{DURIAN_400_DARK, PANDAN_400_DARK};
        let key = self.threads[id].key;
        let live = self.live.as_ref();
        if live.is_some_and(|live| live.waiting(key)) {
            Some((
                appearance::fruit(DURIAN_400_DARK, 0x7f5707),
                "Waiting for approval",
            ))
        } else if live.is_some_and(|live| live.working(key)) {
            Some((appearance::fruit(0x5b9adf, 0x225b96), WORKING))
        } else if self.unread.contains(id) {
            Some((appearance::fruit(PANDAN_400_DARK, 0x286924), "Ready"))
        } else {
            None
        }
    }

    fn quick_actions(&self, id: &str) -> bool {
        let t = &self.threads[id];
        let idle = !self
            .live
            .as_ref()
            .is_some_and(|live| live.waiting(t.key) || live.working(t.key));
        idle && (t.reply.branch().is_some() || t.reply.has_messages())
            && self.groups.active.iter().any(|active| active == id)
    }

    pub(super) fn order(&self) -> Vec<&str> {
        self.thread_rows().map(|row| self.id(row.id)).collect()
    }

    pub(super) fn sidebar(&self, compact: bool) -> View<Action> {
        self.sidebar_with_controls(compact, None)
    }

    pub(crate) fn sidebar_with_controls(
        &self,
        compact: bool,
        custom: Option<View<Action>>,
    ) -> View<Action> {
        let height = if compact { 44 } else { 32 };
        let palette = button(
            "palette",
            "Command palette",
            Action::Navigate(navigation::Event::Open(
                navigation::Page::Commands,
                "palette",
            )),
        )
        .width(136)
        .height(height)
        .icon(appearance::icon(icons::COMMAND, "").bytes)
        .control_style(appearance::sidebar_icon());
        let brand = label("sidebar", "bruhs").width(44).height(14);
        let chat = &self
            .components(compact, !self.threads[&self.current].draft.is_empty())
            .chat;
        let search = input("filter", &chat.search, &self.query, Action::Search)
            .navigates("threads")
            .on_cancel(Action::Clear);
        let (header, search) = if cfg!(target_os = "macos") {
            let logo = label("brand-mark", "")
                .width(20)
                .height(20)
                .control_style(ControlStyle {
                    svg: Some(include_bytes!("../../bruhs-desktop/assets/bruhs.svg")),
                    ..ControlStyle::default()
                });
            let magnifier =
                label("search-mark", "")
                    .width(16)
                    .height(16)
                    .control_style(ControlStyle {
                        svg: Some(appearance::icon(icons::SEARCH, "").bytes),
                        text: appearance::theme().secondary,
                        ..ControlStyle::default()
                    });
            (
                row([
                    spacer().width(
                        self.title_inset
                            .saturating_sub(if compact { 12 } else { 8 }),
                    ),
                    logo,
                    spacer().width(6),
                    brand,
                    spacer(),
                    palette,
                    spacer().width(u16::from(compact)),
                ])
                .gap(0),
                row([
                    spacer().width(8),
                    magnifier,
                    spacer().width(6),
                    search.plain_field().height(16).control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                            ..appearance::theme().body
                        },
                        ..ControlStyle::default()
                    }),
                ])
                .gap(0)
                .center_items(),
            )
        } else {
            (row([brand, spacer(), palette]), search.height(height))
        };
        let header = header.center_items().height(28);
        if !compact
            && !matches!(
                self.dock.page,
                dock::Page::Chat | dock::Page::Terminal | dock::Page::Workbench
            )
        {
            let controls = if let Some(custom) = custom {
                custom
            } else if self.dock.page == dock::Page::Search {
                self.search_sidebar()
            } else if self.dock.page == dock::Page::Crew {
                self.crew_sidebar()
            } else if self.dock.page == dock::Page::Automations {
                self.automation_sidebar()
            } else if self.dock.page == dock::Page::Life {
                self.dock.life.sidebar()
            } else if self.dock.page == dock::Page::Inbox {
                self.dock.inbox.sidebar()
            } else if self.dock.page.library() {
                self.library_sidebar()
            } else if self.dock.page.agenda() {
                self.agenda_sidebar()
            } else {
                self.dock.board.sidebar()
            };
            return framed_sidebar(column([header, controls, self.dock(false)]));
        }
        let mut contents = vec![
            header,
            row([
                search,
                spacer().width(if cfg!(target_os = "macos") { 12 } else { 4 }),
                button(
                    "scope",
                    self.scope_label(),
                    Action::Navigate(navigation::Event::Open(navigation::Page::Scope, "scope")),
                )
                .width(66)
                .height(height)
                .icon(
                    appearance::icon(
                        if self.scope.is_empty() {
                            icons::FOLDER
                        } else {
                            icons::FOLDER_SEARCH
                        },
                        "",
                    )
                    .bytes,
                )
                .control_style(appearance::sidebar_icon()),
                spacer().width(4),
                button(
                    "new",
                    &chat.new_thread,
                    Action::NewThread {
                        inherit_project: false,
                    },
                )
                .width(chat.new_width)
                .height(height)
                .icon(appearance::icon(icons::SQUARE_PEN, "").bytes)
                .control_style(appearance::sidebar_icon()),
                spacer().width(u16::from(compact)),
            ])
            .gap(0)
            .height(height),
        ];
        let mut list = list_box("threads", "Threads", self.rows.clone(), Action::Open);
        if self.arrangeable() {
            list = list.movable_rows();
        }
        let list = list
            .on_context_menu(shelf::command)
            .edit_command("rename")
            .active_row(self.threads[&self.current].key);
        let empty = !self.query.trim().is_empty() && self.rows.items().is_empty();
        let list = if empty {
            column([
                spacer().height(24),
                row([label("no-matches", "No threads match.")
                    .height(if cfg!(target_os = "macos") { 14 } else { 18 })
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        centered: true,
                        ..Default::default()
                    })])
                .height(18)
                .center_items(),
                list,
            ])
            .gap(0)
        } else if let Some((key, value)) = self.rename.as_ref().filter(|_| !self.rename_in_header) {
            let colors = appearance::prose().palette;
            let fill = appearance::overlay(appearance::sidebar(), Rgb(255, 255, 255), 5);
            let edit = input("rename", "Thread title", value, Action::EditTitle)
                .row_title("threads", *key)
                .on_cancel(Action::CancelRename)
                .on_submit(Action::CommitTitle {
                    restore_focus: true,
                })
                .on_blur(Action::CommitTitle {
                    restore_focus: false,
                })
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: appearance::prose().strong,
                        size: tokens::APP_INPUT_TEXT_SIZE,
                        ..appearance::theme().body
                    },
                    fill: Some(fill),
                    selection: Some(appearance::overlay(
                        fill,
                        Rgb::from_hex(colors.accent[4]),
                        24,
                    )),
                    border: Some(Rgb::from_hex(colors.accent[3])),
                    radius: 8,
                    text_padding: Some((11, 2)),
                    ..Default::default()
                })
                .height(if cfg!(target_os = "macos") { 0 } else { 32 });
            column([list, edit]).gap(0)
        } else {
            list
        };
        contents.push(if cfg!(target_os = "macos") && !compact {
            list.flush_right()
        } else {
            list
        });
        if !empty && !self.query.trim().is_empty() {
            contents.push(label(
                "count",
                match self.thread_rows().count() {
                    0 => "No visible threads".to_owned(),
                    1 => "1 visible thread".to_owned(),
                    n => format!("{n} visible threads"),
                },
            ));
        }
        if let Some(status) = &self.titles.status {
            contents.push(
                label(titles::STATUS, status.as_str())
                    .height(44)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..ControlStyle::default()
                    }),
            );
        }
        if let Some(undo) = &self.undo_shelf {
            contents.push(
                row([
                    label("shelf-status", undo.message),
                    button("undo-shelf", "Undo", Action::UndoShelf).width(68),
                ])
                .height(44)
                .center_items(),
            );
        }
        contents.push(self.dock(compact));
        let sidebar = column(contents);
        if compact {
            sidebar.background(appearance::sidebar())
        } else {
            framed_sidebar(sidebar)
        }
    }
}

#[cfg(test)]
mod tests;
