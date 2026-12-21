use super::*;

impl App for Sidebar {
    type Action = Action;
    fn compact_panel(&self) -> Option<peel::CompactPanel> {
        self.recording_panel()
    }
    fn widget_message(&self, key: Key, id: u64, packet: String) -> Option<Action> {
        (key == "reply").then_some(Action::Widget(snapshot::WidgetCommand::Packet(id, packet)))
    }
    fn title_bar(&self) -> Option<peel::TitleBar> {
        Some(peel::TitleBar {
            buttons: (12, 15),
            leading: 88,
        })
    }

    fn set_title_bar_inset(&mut self, leading: u16) {
        self.title_inset = leading;
    }

    fn suspended_editor(&self) -> Option<(Key, u64)> {
        self.dock
            .page
            .away()
            .then(|| ("draft", self.threads[&self.current].key))
    }
    fn start(&mut self, cx: &mut Context<Action>) {
        let _appearance = self.appearance.enter();
        #[cfg(all(feature = "live-components", debug_assertions))]
        self.start_component_updates(cx);
        self.visit_page();
        self.arm_snooze(cx);
        self.observe_script_shelves(cx);
        self.panel_project_changed(cx);
        self.check_account(cx);
        self.start_runtime_checks(cx);
        self.start_checkout_refresh(cx);
        self.arm_pull_checks(cx);
        self.watch_keymap(cx);
        self.reconcile_trust(cx);
        self.arm_quota(cx);
        self.arm_warm_summary(cx);
        self.resume_cleanup(cx);
        self.resume_titles(cx);
        self.reconcile_widgets(cx);
        self.reconcile_pictures(cx);
        if self.live.is_some() {
            cx.focus(self.dock.move_in.first_focus());
        }
    }

    fn activation_changed(&mut self, active: bool, _: &mut Context<Action>) {
        self.alerts.set_active(active);
    }

    fn alert_activated(&self, target: &str) -> Option<Action> {
        self.alert_target(target)
    }

    fn drop_files(&self, zone: Key, paths: Vec<std::path::PathBuf>) -> Option<Action> {
        (zone == "composer")
            .then(|| self.dropped_files(paths))
            .flatten()
    }

    fn label_double_clicked(&self, label: Key) -> Option<Action> {
        self.title_double_clicked(label)
    }

    fn row_tooltip(&self, list: Key, id: u64) -> Option<peel::RowTooltip> {
        if list != "threads" {
            return None;
        }
        let _appearance = self.appearance.enter();
        self.thread_tooltip(id)
    }

    fn move_row(&self, list: Key, id: u64, spot: RowSpot) -> Option<RowMove<Action>> {
        (list == "threads").then(|| self.thread_move(id, spot))?
    }

    fn cancel(&self, focus: Key) -> Option<Action> {
        if self.dock.open() {
            return None;
        }
        if self.dock.page.away() {
            return self.workspace_cancel();
        }
        self.cancel_chat_input(focus)
    }

    fn page_punctuation(&self) -> bool {
        true
    }
    fn page_only(&self, action: &Action) -> bool {
        matches!(action, Action::Dock(dock::Event::Dispatch(_)))
    }
    fn dismiss_shortcut(&self, key: Shortcut, focus: Option<ShortcutFocus>) -> bool {
        if key.key == ShortcutKey::Tab && !key.primary && !key.alt {
            return self.hero_picker_open();
        }
        self.shortcut_command(key, focus) == Some("dialog.dismiss")
    }
    fn dialog_key(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        self.dock
            .settings_find(ch == '/')
            .or_else(|| self.usage_character(ch, focus))
    }
    fn page_key(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        self.page_character(ch, focus)
    }

    fn shortcut_press(
        &self,
        shortcut: Shortcut,
        focus: Option<ShortcutFocus>,
        selection: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<ShortcutPress<Action>> {
        if self.dock.open() {
            if self.dock.boards.editing() {
                return self
                    .dock
                    .boards
                    .shortcut(shortcut)
                    .map(ShortcutPress::Action);
            }
            if self.dock.library.editing() {
                return self
                    .dock
                    .library
                    .shortcut(shortcut)
                    .map(ShortcutPress::Action);
            }
            if let Some(press) = self.dock.dialog_shortcut(shortcut, focus) {
                return Some(ShortcutPress::Action(press));
            }
            if let Some(action) = self.settings_focus_key(shortcut, focus) {
                return Some(ShortcutPress::Action(action));
            }
            if let Some(action) = self.usage_shortcut(shortcut, focus) {
                return Some(ShortcutPress::Action(action));
            }
            let find = shortcut == Shortcut::character('f', false, false);
            return self.dock.settings_find(find).map(ShortcutPress::Action);
        }
        if self.snooze.open() || self.details_modal() || self.panel.choosing_editor() {
            return None;
        }
        if self.dictation().is_some_and(chat::Dictation::visible) {
            return self.press_dictation(shortcut, selection);
        }
        let editable = focus.is_some_and(|f| f.accepts_text);
        let focus = focus.map(|f| f.key);
        if let Some(action) = self.local_reply_key(shortcut, focus) {
            return Some(ShortcutPress::Action(action));
        }
        if let Some(action) = self.composer_key(shortcut, focus, selection) {
            return Some(ShortcutPress::Action(action));
        }
        let ctx = self.binding_context(focus, editable);
        let command = self.command_for(shortcut, &ctx);
        if self.models.is_open() {
            if command == Some("effort.menu") {
                return self.effort_shortcut(focus).map(ShortcutPress::Action);
            }
            return self
                .models
                .shortcut(shortcut, command)
                .map(ShortcutPress::Action);
        }
        if command.is_none() && self.picker.is_none() && self.menu.is_none() {
            return self.script_shortcut(shortcut).map(ShortcutPress::Action);
        }
        let command = command?;
        if self.picker.is_some() {
            return (command == "command.palette")
                .then_some(ShortcutPress::Action(Action::CloseProjects));
        }
        if self.menu.is_some() {
            return (command == "command.palette").then_some(ShortcutPress::Action(
                Action::Navigate(navigation::Event::Close),
            ));
        }
        if let Some(action) = self.workspace_focus_key(command, focus) {
            return Some(ShortcutPress::Action(action));
        }
        if let Some(action) = self.page_command(command, focus, &ctx) {
            return Some(ShortcutPress::Action(action));
        }
        if self.dock.page.away()
            && !matches!(
                command,
                "command.palette"
                    | "search.open"
                    | "thread.import"
                    | "capture.open"
                    | "calendar.planDay"
                    | "chat.new"
                    | "sidebar.toggle"
                    | "settings.open"
                    | "thread.previous"
                    | "thread.next"
            )
            && !(self.dock.page == dock::Page::Terminal && command == "terminal.toggle")
            && !command.starts_with("thread.jump.")
        {
            return None;
        }
        match command {
            "mention.file"
                if self.live.is_some() && !self.prompts.is_open() && self.slash.dialog_closed() =>
            {
                Some(Action::Mention(chat::mentions::Event::Start))
            }
            "search.open" => Some(Action::Dock(dock::Event::OpenSearch)),
            "thread.import" if self.can_import_thread() => Some(self.import_thread(focus)),
            "capture.open" if self.can_capture() => Some(self.capture_shortcut(focus)),
            "calendar.planDay" => Some(Action::Dock(dock::Event::PlanDay)),
            "settings.open" => Some(Action::Dock(dock::Event::Settings(
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "voice.dictate" if matches!(focus, Some("draft" | "reply" | "dictate")) => {
                return self.press_dictation(shortcut, selection);
            }
            "command.palette" => Some(Action::Navigate(navigation::Event::Open(
                navigation::Page::Commands,
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "snapshot.capture"
                if self
                    .live
                    .as_ref()
                    .and_then(|live| live.store.as_ref())
                    .is_some_and(chat::FileStore::can_capture) =>
            {
                Some(Action::Files(chat::FileEvent::Capture))
            }
            "draft.stash" if ctx.composer_focus => Some(Action::Prompt(prompts::Command::Stash)),
            "model.picker" => Some(model_picker::open(false)),
            "workspace.menu" | "worktree.previous" => self.placement_shortcut(command),
            "branch.menu" => self.branch_shortcut(),
            "project.openInEditor" => self.folder_editor_shortcut(focus),
            "effort.menu" => self.effort_shortcut(focus),
            "thread.undo" if self.undo_shelf.is_some() => Some(Action::UndoShelf),
            "thread.pin" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Pin,
            )),
            "thread.settle" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Settle,
            )),
            "thread.copyLink" | "thread.copyResumeCommand" | "thread.copyMarkdown" => {
                self.thread_copy_shortcut(command)
            }
            "pull.copyLink" | "pull.copyNumber" if self.panel.available() => {
                Some(Action::Panel(panel::Event::CopyPull {
                    link: command == "pull.copyLink",
                }))
            }
            "rightPanel.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(None)))
            }
            "rightPanel.close" if self.panel.open => Some(Action::Panel(panel::Event::Close)),
            "chat.find" => self
                .panel
                .find_action(focus)
                .or_else(|| self.thread_find_action(focus)),
            "preview.toggle" if self.panel.available() => Some(Action::Panel(
                panel::Event::Toggle(Some(panel::Tool::Preview)),
            )),
            "diff.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(Some(panel::Tool::Diff))))
            }
            "tasks.toggle" if self.panel.available() => Some(Action::Panel(panel::Event::Toggle(
                Some(panel::Tool::Tasks),
            ))),
            "terminal.toggle" if self.terminal.available() => {
                Some(Action::Terminal(terminal::Event::Toggle))
            }
            "sidebar.toggle" => Some(Action::ToggleSidebar),
            "chat.new" => Some(Action::NewThread {
                inherit_project: true,
            }),
            "thread.previous" => Some(Action::Step(-1)),
            "thread.next" => Some(Action::Step(1)),
            command => {
                let [digit @ b'1'..=b'9'] = command.strip_prefix("thread.jump.")?.as_bytes() else {
                    return None;
                };
                let row = self.thread_rows().nth(usize::from(digit - b'1'))?;
                Some(Action::Open(row.id))
            }
        }
        .map(ShortcutPress::Action)
    }

    fn prepare_view(&mut self, bounds: Rect) {
        self.prepare_inbox(bounds);
        let _appearance = self.appearance.enter();
        if self.dock.page == dock::Page::Boards {
            self.dock.boards.title_inset = self.title_inset;
            self.dock.boards.prepare(bounds);
            return;
        }
        if self.dock.page == dock::Page::Terminal {
            self.prepare_terminal_page(bounds);
            return;
        }
        self.prepare_calendar(bounds);
        if self.dock.page == dock::Page::Tasks {
            self.prepare_tasks(bounds);
        }
        self.prepare_panel(bounds);
        self.prepare_details(self.terminal.chat_bounds(bounds));
    }

    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let _appearance = self.render_appearance().enter();
        if self.picker.is_some() && self.dock.page == dock::Page::Tasks {
            return self.project_dialog(bounds);
        }
        if self.dock.open() {
            return self.dock_dialog(bounds);
        }
        self.widget_dialog(bounds)
            .or_else(|| self.remove_dialog(bounds))
            .or_else(|| self.task_thread_dialog(bounds))
            .or_else(|| self.language_dialog(bounds))
            .or_else(|| self.slash_dialog(bounds))
            .or_else(|| self.dictation_dialog(bounds))
            .or_else(|| self.models.dialog(bounds))
            .or_else(|| self.export_dialog(bounds))
            .or_else(|| self.context_dialog(bounds))
            .or_else(|| self.project_dialog(bounds))
            .or_else(|| self.navigation_dialog(bounds))
            .or_else(|| self.snooze_dialog(bounds))
            .or_else(|| self.details_dialog(bounds))
            .or_else(|| {
                if self.dock.page.away() {
                    None
                } else {
                    self.panel_overlay(bounds)
                }
            })
    }

    fn dialog_full_screen(&self) -> bool {
        self.widget_full_screen()
    }

    fn dialog_row(&self) -> Option<(Key, u64)> {
        if self.dock.open() {
            return None;
        }
        self.snooze.anchored_row().map(|id| ("threads", id))
    }

    fn dialog_backdrop(&self) -> Option<(peel::Rgb, u8)> {
        let _appearance = self.render_appearance().enter();
        if self.dock.apps()
            || self.languages.is_open()
            || self.hero_picker_open()
            || self.dock.agenda.drawer
            || self.dock.board.calendar_open()
            || (self.snooze.open() && !self.snooze.custom())
            || self.details_modal()
            || self.panel.adding
            || self.panel.scopes_visible()
        {
            return Some((appearance::theme().window, 0));
        }
        (self.dock.open() || self.snooze.custom() || self.removing().is_some())
            .then(|| appearance::controls().modal_backdrop())
    }

    fn input_style(&self, multiline: bool, background: Option<peel::Rgb>) -> Option<ControlStyle> {
        let _appearance = self.render_appearance().enter();
        Some(appearance::field_style(multiline, background))
    }

    fn scrollbar_style(&self) -> Option<peel::ScrollbarStyle> {
        let _appearance = self.render_appearance().enter();
        let palette = appearance::prose().palette;
        Some(peel::ScrollbarStyle {
            thumb: peel::Rgb::from_hex(palette.text[4]),
            active: peel::Rgb::from_hex(palette.text[3]),
        })
    }

    fn theme(&self) -> Option<peel::Theme> {
        let _appearance = self.render_appearance().enter();
        let mut theme = appearance::theme();
        theme.heading.size = tokens::CHAT_HERO_SIZE;
        theme.secondary = appearance::small_label();
        Some(theme)
    }

    fn view(&self) -> View<Action> {
        self.view_for(Rect {
            width: 1280.,
            height: 640.,
            ..Rect::default()
        })
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        let _appearance = self.render_appearance().enter();
        let compact = bounds.width < bruhs_models::logic::layout::SM_BREAKPOINT;
        if compact && !self.compact_detail {
            return self.recording_wrap(self.sidebar(true).padding(12));
        }
        if let Some(view) = self.workspace_view(compact, bounds) {
            return self.recording_wrap(view);
        }
        let current = &self.threads[&self.current];
        let found = self.thread_found();
        let composer = appearance::composer();
        let surface = composer.fill;
        let ring = composer.border;
        let radius = tokens::CHAT_COMPOSER_RADIUS;
        let inset = tokens::CHAT_COMPOSER_INPUT_INSET - 1;
        let chat = &self.components(compact, !current.draft.is_empty()).chat;
        let bottom_padding = chat.bottom_padding;
        let prompt_style = TextStyle {
            foreground: Some(composer.value),
            font: appearance::prompt_font(),
            size: tokens::APP_INPUT_TEXT_SIZE,
            ..appearance::theme().body
        };
        let input = editor(
            "draft",
            bruhs_models::logic::commands::COMPOSER_PLACEHOLDER,
            current.key,
            &current.draft,
            Action::Draft,
        )
        .control_style(ControlStyle {
            radius: radius - 1,
            fill: Some(surface),
            placeholder: Some(composer.placeholder),
            editor_completion: self.prompt_completion(),
            caret: Some(composer.caret),
            selection: Some(composer.selection),
            text: prompt_style,
            text_padding: Some((inset, inset)),
            editor_bottom_padding: Some(bottom_padding),
            line_height: Some(f64::from(tokens::CHAT_COMPOSER_LINE_HEIGHT)),
            ..ControlStyle::default()
        });
        let rich = |view: View<Action>| {
            view.editor_presentation(appearance::draft_presentation())
                .on_editor_header(chat::languages::header)
        };
        let input = if let Some(live) = &self.live {
            let input = if live.formatting.plain {
                input
            } else {
                rich(input)
            };
            let modifier = live.send_shortcut.requires_modifier(&current.draft);
            let input = match (live.formatting.plain, modifier) {
                (true, true) => input.on_command(chat::composer::plain_newline),
                (true, false) => input
                    .on_command(chat::composer::plain_edit)
                    .on_submit(Action::Submit),
                (false, true) => input.on_command(chat_newline),
                (false, false) => input.on_command(chat_edit).on_submit(Action::Submit),
            };
            let input = match live.recall_arrows(current) {
                Some((older, newer)) => input.on_arrows(older, newer),
                None => input,
            };
            self.mention_input(self.slash_input(input))
        } else {
            rich(input).on_command(markdown_edit)
        };
        let pane_width = self.pane_width(bounds);
        let desktop_min = if cfg!(target_os = "macos") && self.live.is_some() {
            392.
        } else {
            480.
        };
        let gutter = if !compact && pane_width >= desktop_min {
            chat.gutter
        } else {
            0
        };
        let content_width = pane_width - f64::from(2 * gutter);
        let footer_height = self.prompt_footer_height(compact, content_width);
        let min_rows = u16::try_from(tokens::CHAT_COMPOSER_MIN_ROWS).expect("composer row count");
        let width = self.conversation_width(pane_width, gutter);
        let panel = self.composer_files(current, width, self.terminal.chat_bounds(bounds).height);
        let language = if self.live.as_ref().is_some_and(|live| live.formatting.plain) {
            None
        } else {
            self.languages.trigger(&current.draft)
        };
        let limit = self.live.as_ref().and_then(|_| chat::limit_hint(current));
        let queue = self
            .live
            .as_ref()
            .and_then(|live| live.composer_queue(current, compact, content_width));
        let draft_height = 2 * tokens::CHAT_COMPOSER_INPUT_INSET
            + bottom_padding
            + min_rows * tokens::CHAT_COMPOSER_LINE_HEIGHT
            + footer_height
            + panel.as_ref().map_or(0, |(_, height)| *height)
            + if language.is_some() {
                tokens::CONTROL_HEIGHT
            } else {
                0
            }
            + if limit.is_some() {
                chat::LIMIT_HINT_HEIGHT
            } else {
                0
            }
            + queue.as_ref().map_or(0, |(_, height)| *height);
        let draft_height = draft_height
            + bruhs_ui::controls::composer_growth(
                &input,
                &current.draft,
                prompt_style,
                width,
                self.terminal.chat_bounds(bounds).height * 0.5 - f64::from(draft_height),
            );
        let draft = column([column(
            queue
                .map(|(view, _)| view)
                .into_iter()
                .chain(panel.map(|(view, _)| view))
                .chain(language)
                .chain([input])
                .chain(limit)
                .chain([
                    self.prompt_footer(compact, content_width),
                    spacer().height(inset),
                ]),
        )
        .gap(0)
        .background(surface)
        .drop_background(appearance::drop_fill())
        .corner_radius(radius - 1)])
        .padding(1)
        .height(draft_height)
        .background(ring)
        .focus_background_for("draft", appearance::focus_ring(surface))
        .corner_radius(radius);
        let draft = if self.live.as_ref().is_some_and(|live| live.store.is_some()) {
            draft.accept_files("composer", appearance::drop_ring())
        } else {
            draft
        };
        let (draft, draft_height) = self.with_placement_strip(current, draft, draft_height);
        let (draft, menu_height) = self.mention_view(draft, draft_height, compact);
        let reply = current
            .reply
            .transcript_snapshot(self.panel.available().then_some(current.key));
        let progress = self
            .live
            .as_ref()
            .filter(|_| reply.utf16_len() > 0)
            .and_then(|live| live.working_row(current, compact));
        let notice = if let Some(live) = &self.live {
            live.notice(current, progress.is_some())
        } else {
            Some(self.workspace_copy.as_ref().map_or_else(
                || label("notice", "Offline. Drafts stay in memory"),
                workspace_copy::CopyWriter::notice,
            ))
        };
        let setup = self
            .live
            .as_ref()
            .filter(|live| !live.missing_project(current) && !live.failed_save())
            .and_then(|live| live.account.as_ref())
            .and_then(|account| account.banner(current, content_width, &self.setup_offer(current)));
        let trust = self.trust_banner(content_width);
        let answering = self
            .live
            .as_ref()
            .is_some_and(|live| live.needs_answer(current.key));
        let offline = self.live.is_none() && self.workspace_copy.is_none();
        let card = self.live.as_ref().is_none_or(|live| live.alert(current));
        let banner = setup.or_else(|| {
            if let Some(feedback) = self
                .live
                .as_ref()
                .filter(|_| !card)
                .and_then(|live| live.feedback_view(current.key, content_width, answering))
            {
                return Some(feedback);
            }
            let notice = notice?;
            Some(if answering || !card {
                notice.height(20)
            } else if offline {
                notice_card(
                    icons::PLUG,
                    label("notice", "Offline").control_style(ControlStyle {
                        text: peel::TextStyle {
                            font: appearance::prose().strong,
                            ..appearance::theme().body
                        },
                        ..Default::default()
                    }),
                    Some("Messages can’t be sent here. Drafts last until you quit."),
                )
            } else if self.live.is_none() {
                notice_card(icons::PLUG, notice, None)
            } else {
                notice_card(icons::INFO, notice, None)
            })
        });
        let body =
            if self.prompts.is_open() {
                column([
                    self.prompts
                        .panel(!current.draft.trim().is_empty(), compact),
                    draft,
                ])
            } else if reply.utf16_len() == 0 {
                column(
                    [spacer(), self.hero(current, content_width)]
                        .into_iter()
                        .chain(banner)
                        .chain(trust)
                        .chain([draft, spacer().flex_basis(menu_height)]),
                )
            } else {
                let mut body = Vec::new();
                if let Some(title) = current
                    .reply
                    .activity_label()
                    .filter(|_| !cfg!(any(target_os = "macos", target_os = "ios")))
                {
                    body.push(
                        button("activity", title, Action::ToggleActivity).height(if compact {
                            44
                        } else {
                            32
                        }),
                    );
                }
                let transcript = document(
                    "reply",
                    if self.live.is_some() {
                        "Conversation"
                    } else {
                        "Saved conversation"
                    },
                    reply,
                )
                .text_actions(current.reply.actions())
                .hover_reveals(current.reply.reveals())
                .control_style(ControlStyle {
                    fill: Some(appearance::theme().window),
                    text_padding: Some((TRANSCRIPT_SIDE_PADDING, TRANSCRIPT_TOP_PADDING)),
                    search_match: self.find_match(found.as_ref()),
                    #[cfg(target_os = "macos")]
                    scroll_to_end: Some(&snapshot::History::SCROLL_TO_END),
                    ..ControlStyle::default()
                });
                let transcript = match progress {
                    Some((footer, height)) => transcript.scroll_footer(footer, height),
                    None => transcript,
                };
                body.push(if answering {
                    transcript.flex_basis(48)
                } else {
                    transcript
                });
                if self
                    .live
                    .as_ref()
                    .is_some_and(|live| live.can_send(current))
                    && current.reply.can_retry()
                {
                    body.push(
                        button("retry", "Retry", Action::RetryTurn(current.key))
                            .height(if compact { 44 } else { 32 }),
                    );
                }
                body.extend(banner);
                if let Some(live) = &self.live {
                    body.extend(live.permission(
                        current.key,
                        compact,
                        self.terminal.chat_bounds(bounds).height,
                    ));
                    body.extend(self.secret_card(content_width, bounds.height));
                }
                body.extend(trust);
                body.push(draft);
                let body = column(body);
                if answering {
                    body.gap(4)
                } else {
                    body
                }
            };
        let body = match self.find_bar(pane_width, found.as_ref()) {
            Some(bar) => column([bar, body]).gap(0),
            None => body,
        };
        let body = match self.fork_source(pane_width) {
            Some(source) => column([source, body]).gap(0),
            None => body,
        };
        let body = match self.alerts.view() {
            Some(notice) => column([notice, body]).gap(8),
            None => body,
        };
        let leading = if self.visible && !compact {
            0
        } else {
            self.title_inset
        };
        let pane_width = pane_width - f64::from(leading);
        let tight = cfg!(target_os = "macos") && pane_width < 360.;
        let mut controls = vec![if compact {
            let back = button("back", "Threads", Action::Back)
                .width(if pane_width < 400. { 74 } else { 88 })
                .height(44);
            if tight {
                back.icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
            } else {
                back
            }
        } else {
            button(
                "toggle",
                if self.visible {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                Action::ToggleSidebar,
            )
            .width(122)
            .icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
        }];
        let crumbs = [
            self.project_crumb(current, pane_width),
            label("crumb-slash", "/")
                .width(8)
                .height(16)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[5])),
                        ..appearance::theme().body
                    },
                    ..ControlStyle::default()
                }),
            self.header_title(current),
        ];
        let stacked = if cfg!(target_os = "macos") {
            leading > 0 && pane_width < 280.
        } else {
            pane_width < 590.
        };
        let second_row = if stacked {
            controls.push(spacer());
            Some(row(crumbs).center_items().padding(6).height(44))
        } else {
            controls.extend(crumbs);
            None
        };
        let can_step = self.thread_rows().next().is_some();
        let narrow = pane_width < 790.;
        let small = pane_width < 400.;
        let icon_group = cfg!(target_os = "macos") && !compact;
        let height = if compact { 44 } else { 32 };
        let details = button(
            "details-toggle",
            if cfg!(target_os = "macos") || !narrow {
                "Thread details"
            } else {
                "Details"
            },
            Action::Details(details::Event::Open),
        )
        .width(if narrow { 76 } else { 144 })
        .height(if tight { 32 } else { height })
        .icon(appearance::icon(icons::SQUARE_MENU, "").bytes);
        let toggle = |view: View<Action>, open| {
            let view = view.expanded(open);
            if icon_group {
                appearance::controls().header_toggle(view, open)
            } else {
                view
            }
        };
        let details = toggle(details, self.details.is_some());
        let steps = [
            if self.terminal.available() {
                let button = button(
                    "terminal-toggle",
                    self.keybindings.hints.terminal.as_str(),
                    Action::Terminal(terminal::Event::Toggle),
                )
                .width(if narrow { 82 } else { 150 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_BOTTOM, "").bytes);
                toggle(button, self.terminal.open)
            } else {
                button(
                    "previous",
                    if narrow {
                        "Previous"
                    } else {
                        "Previous thread"
                    },
                    Action::Step(-1),
                )
                .enabled(can_step)
                .width(if small {
                    82
                } else if narrow {
                    88
                } else {
                    150
                })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_LEFT, "").bytes)
            },
            if self.panel.available() {
                let button = button(
                    "panel-toggle",
                    if narrow && !cfg!(target_os = "macos") {
                        "Panel"
                    } else {
                        self.keybindings.hints.panel.as_str()
                    },
                    Action::Panel(panel::Event::Toggle(None)),
                )
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes);
                toggle(button, self.panel.open)
            } else {
                button(
                    "next",
                    if narrow { "Next" } else { "Next thread" },
                    Action::Step(1),
                )
                .enabled(can_step)
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_RIGHT, "").bytes)
            },
        ];
        if icon_group {
            let [previous, next] = steps;
            controls.push(
                row([details, previous, next])
                    .gap(0)
                    .width(100)
                    .center_items(),
            );
        } else {
            controls.push(details);
            controls.extend(steps);
        }
        let header = row([
            spacer().width(if leading > 0 {
                leading.saturating_sub(if compact { 6 } else { 8 })
            } else if compact {
                0
            } else {
                4
            }),
            row(controls).gap(if small { 3 } else { 8 }).center_items(),
        ])
        .gap(0);
        let header = if compact {
            header.padding(6).height(56)
        } else {
            column([spacer().height(1), header.padding_xy(6, 5).height(42)])
                .gap(0)
                .height(43)
        };
        let rule = appearance::pane_border(appearance::theme().window);
        let pane = column(
            std::iter::once(header)
                .chain(second_row)
                .chain(self.recording_bar())
                .chain([
                    spacer().height(1).background(rule),
                    self.conversation(body, gutter),
                ])
                .chain(if self.panel.side_terminal() {
                    None
                } else {
                    self.terminal.panel(bounds, pane_width)
                }),
        )
        .gap(0);
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane])
            .chain(
                (self.panel.docked() > 0).then(|| self.panel_view(bounds).width(self.panel.width)),
            ))
        .gap(0)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        #[cfg(all(feature = "live-components", debug_assertions))]
        if let Action::ComponentUpdate(line) = action {
            if let Some(line) = line {
                self.component_update(&line, cx);
            }
            return;
        }
        let _appearance = self.appearance.enter();
        let notify = self.dock.phone.running
            && matches!(
                action,
                Action::Received { .. }
                    | Action::Slash(chat::slash::Event::Confirm(_))
                    | Action::Submit
                    | Action::Composer(_)
                    | Action::Queue(_)
                    | Action::RetryTurn(_)
                    | Action::Archive(_)
                    | Action::SetProject(_)
                    | Action::CommitTitle { .. }
                    | Action::Permission(_)
                    | Action::Secret(_)
                    | Action::Folder(_)
                    | Action::Model(_)
                    | Action::NewThread { .. }
            );
        let previous = self.dock.page;
        let check_branches = matches!(
            action,
            Action::Archive(_)
                | Action::Placement(_)
                | Action::Submit
                | Action::RetryTurn(_)
                | Action::Queue(_)
        );
        let drafted = self.drafted();
        self.apply_action(action, cx);
        self.update_sleep_prevention();
        if let (Some(before), Some(after)) = (drafted, self.drafted()) {
            if before.0 == after.0 && before.1 != after.1 {
                self.refresh();
                cx.keep_selection("threads");
            }
        }
        self.reconcile_mentions(cx);
        self.reconcile_language();
        if let Some(live) = self.live.as_mut().filter(|live| live.formatting.pending()) {
            live.formatting.reconcile(self.threads.get(&self.current));
        }
        self.reconcile_trust(cx);
        self.reconcile_secret();
        self.reconcile_unread(cx);
        self.observe_script_shelves(cx);
        if check_branches {
            self.arm_pull_checks(cx);
        }
        self.reconcile_widgets(cx);
        self.reconcile_pictures(cx);
        self.record_page_change(previous, cx);
        if previous == dock::Page::Search && self.dock.page != previous {
            self.dock.search.leave(cx);
        }
        if previous == dock::Page::Boards && self.dock.page != previous {
            self.dock.boards.leave(cx);
        }
        if previous == dock::Page::Inbox && self.dock.page != previous {
            self.dock.inbox.leave(cx);
        }
        if previous == dock::Page::Life && self.dock.page != previous {
            self.dock.life.leave(cx);
        }
        if previous == dock::Page::Meetings && self.dock.page != previous {
            self.dock.agenda.leave_history(cx);
        }
        if previous.library() && !self.dock.page.library() {
            self.dock.library.leave(cx);
        }
        if self.dock.phone.offering && !self.sharing_open() {
            self.control_phone(phone::Command::Cancel, cx);
        }
        if notify {
            if let Some(host) = &self.dock.host {
                host.borrow_mut().changed();
            }
        }
    }
}
