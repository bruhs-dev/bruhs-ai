use super::*;
mod panes;
use bruhs_models::{
    num::ToIntSaturating, DELETE_CONVERSATION_DETAIL, DELETE_CONVERSATION_TITLE, INBOX_LOADING,
    INBOX_LOAD_FAILED, INBOX_LOAD_FAILED_DETAIL, REPLY_HINT,
};
use peel::{editor, input};

fn action_style(style: ControlStyle) -> ControlStyle {
    ControlStyle {
        #[cfg(target_os = "macos")]
        return_activates: true,
        #[cfg(target_os = "macos")]
        tab_moves_focus: true,
        ..style
    }
}

fn control(key: Key, name: &str, cmd: Command) -> View<Action> {
    button(key, name, command(cmd)).control_style(appearance::outline(
        &appearance::theme(),
        appearance::theme().surface,
    ))
}

fn tab(key: Key, name: &str, cmd: Command, group: Key, selected: bool) -> View<Action> {
    let item = button(key, name, command(cmd))
        .radio_group(group, selected)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            centered: true,
            ..Default::default()
        });
    if selected {
        item.background(appearance::theme().selection)
            .corner_radius(7)
    } else {
        item
    }
}

fn tabs(rows: Vec<View<Action>>, narrow: bool) -> Vec<View<Action>> {
    let mut rows = rows;
    let second = if narrow {
        Some(rows.split_off(3))
    } else {
        None
    };
    std::iter::once(rows)
        .chain(second)
        .map(|items| row(items).height(30).gap(4))
        .collect()
}

impl Import {
    fn view(&self, id: u64, narrow: bool) -> View<Action> {
        let mut fields = vec![heading("local-import-title", "Import conversation").height(28)];
        let keys = [
            "local-email",
            "local-slack",
            "local-discord",
            "local-imessage",
            "local-x",
            "local-other",
        ];
        fields.extend(tabs(
            InboxSource::ALL
                .into_iter()
                .zip(keys)
                .map(|(source, key)| {
                    tab(
                        key,
                        source.label(),
                        Command::Source(source),
                        "local-sources",
                        source == self.source,
                    )
                })
                .collect(),
            narrow,
        ));
        fields.push(input("local-from", "From", &self.sender, |s| {
            command(Command::From(s))
        }));
        if self.source == InboxSource::Email {
            fields.push(input(
                "local-address",
                "Email address (optional)",
                &self.address,
                |s| command(Command::Address(s)),
            ));
        }
        fields.push(input(
            "local-subject",
            "Subject (optional)",
            &self.subject,
            |s| command(Command::Subject(s)),
        ));
        fields.push(label("local-message-title", "Message").height(20));
        fields.push(
            editor("local-body", "Message", id, &self.body, |s| {
                command(Command::Body(s))
            })
            .control_style(appearance::outline(
                &appearance::theme(),
                appearance::theme().surface,
            )),
        );
        fields.push(
            row([
                spacer(),
                control("local-import-cancel", "Cancel", Command::Back).width(80),
                control("local-import-save", "Import", Command::Create).width(88),
            ])
            .height(34),
        );
        column(fields).gap(8)
    }
}

impl Local {
    pub(super) fn rebuild(&mut self, cx: &mut Context<Action>) {
        let Some(directory) = self.data.directory.as_ref() else {
            return;
        };
        let time = now();
        let accounts = directory.accounts();
        if self
            .account
            .as_ref()
            .is_some_and(|a| !accounts.iter().any(|e| e.account == *a))
        {
            self.account = None;
        }
        let counted = |account: Option<&Account>, item: Item| {
            let count = match self.filter {
                InboxFilter::Inbox => directory.counts(account, time).open,
                InboxFilter::Unread => directory.counts(account, time).unread,
                InboxFilter::Snoozed => directory.counts(account, time).snoozed,
                InboxFilter::Archived | InboxFilter::All => 0,
            };
            if count == 0 {
                item
            } else {
                item.trailing(count.to_string())
            }
        };
        let mut rows = Vec::with_capacity(accounts.len() + 1);
        if accounts.len() > 1 {
            rows.push(counted(None, Item::new(self.row_id, "All accounts")));
        }
        self.accounts.clear();
        for (id, entry) in (self.row_id + rows.len() as u64..).zip(accounts) {
            rows.push(counted(
                Some(&entry.account),
                Item::new(id, entry.account.name().into_owned()),
            ));
            self.accounts.push(entry.account);
        }
        self.row_id += rows.len() as u64;
        self.account_rows = Rows::new(rows).expect("account ids");
        cx.cancel(WAKE);
        if let Some(until) = self
            .data
            .conversations
            .iter()
            .filter_map(|r| r.snoozed_until_ms)
            .filter(|&ms| ms > time)
            .min()
        {
            cx.after(
                WAKE,
                std::time::Duration::from_millis((until - time).unsigned_abs()),
                command(Command::Wake),
            );
        }
        self.rebuild_page();
    }

    pub(super) fn rebuild_page(&mut self) {
        let Some(directory) = self.data.directory.as_ref() else {
            return;
        };
        let time = now();
        self.counts = directory.counts(self.account.as_ref(), time);
        let hits = directory.matching(&self.query, self.filter, self.account.as_ref(), time);
        self.count = hits.len();
        self.page = InboxDirectory::page_start(self.count, self.page) / INBOX_PAGE_SIZE;
        let cards = directory.page(&hits, self.page);
        self.ids = cards.iter().map(|c| c.id.clone()).collect();
        let today = bruhs_ui::calendar::now().date();
        self.rows = Rows::new((self.row_id..).zip(cards).map(|(id, c)| {
            let prefix = if c.unread { "Unread · " } else { "" };
            let marker = if c.important { "★ " } else { "" };
            let status = if c.has_draft {
                "Draft"
            } else {
                c.source.label()
            };
            Item::new(id, format!("{marker}{prefix}{}", c.sender))
                .emphasized(c.unread)
                .detail(c.subject)
                .footer_lead(c.preview)
                .footer(browse::card_date(c.message_at_ms, today, false), None)
                .trailing(status)
        }))
        .expect("conversation ids")
        .with_cells(60, panes::card);
        self.row_id += self.ids.len() as u64;
    }

    fn accounts_view(&self) -> View<Action> {
        let index = self
            .account
            .as_ref()
            .and_then(|a| self.accounts.iter().position(|item| a == item))
            .map(|i| i + usize::from(self.accounts.len() > 1));
        let mut view = list_box(
            "local-accounts",
            "Accounts",
            self.account_rows.clone(),
            |id| command(Command::Account(id)),
        )
        .without_default_selection();
        if let Some(entry) = index.and_then(|i| self.account_rows.items().get(i)) {
            view = view.initial_selection(entry.id).active_row(entry.id);
        }
        view
    }

    pub(in crate::dock::inbox) fn sidebar(&self) -> View<Action> {
        let counts = self.counts;
        column([
            heading("local-account-title", "On this Mac").height(32),
            label(
                "local-counts",
                if counts.needs_reply == 1 {
                    format!("{} unread · 1 needs a reply", counts.unread)
                } else {
                    format!(
                        "{} unread · {} need replies",
                        counts.unread, counts.needs_reply
                    )
                },
            )
            .height(24),
            if self.selected.is_none() && self.import.is_none() && !self.busy() {
                self.accounts_view()
            } else if self.current().is_some()
                && !self.busy()
                && self.inline_menu() == Menu::None
                && !self.loading
                && !self.failed
            {
                self.neighbours()
            } else {
                spacer()
            },
        ])
        .gap(6)
    }

    fn list(&self, narrow: bool, sidebar: bool, connected: bool) -> View<Action> {
        let reader = self.current().is_some();
        let mut body = if reader {
            vec![self.search(connected)]
        } else {
            vec![input(QUERY, "Search conversations", &self.query, |s| {
                command(Command::Query(s))
            })
            .navigates(LIST)]
        };
        if !reader || !sidebar {
            body.extend(self.tabs(narrow));
        }
        if !sidebar && self.accounts.len() > 1 {
            body.push(self.accounts_view().height(74));
        }
        if self.ids.is_empty() {
            body.push(self.empty());
        } else if reader {
            body.push(self.neighbours());
        } else {
            body.push(list_box(
                LIST,
                "Local conversations",
                self.rows.clone(),
                |id| command(Command::Open(id)),
            ));
        }
        if self.count > INBOX_PAGE_SIZE {
            let start = self.page * INBOX_PAGE_SIZE;
            body.push(
                row([
                    control("local-prev", "Previous", Command::Turn(false))
                        .width(86)
                        .enabled(self.page > 0),
                    label(
                        "local-page",
                        format!("{}–{} of {}", start + 1, start + self.ids.len(), self.count),
                    ),
                    control("local-next", "Next", Command::Turn(true))
                        .width(68)
                        .enabled(start + self.ids.len() < self.count),
                ])
                .height(32),
            );
        }
        column(body).gap(8)
    }

    fn actions(&self, item: &Conversation, ask: bool) -> [View<Action>; 3] {
        let theme = appearance::theme();
        let style = || action_style(appearance::outline(&theme, theme.surface));
        [
            control("local-ask", "Ask agent", Command::Ask).enabled(ask),
            control(
                "local-archive",
                if item.archived {
                    "Unarchive"
                } else {
                    "Archive"
                },
                Command::Archive(self.generation),
            )
            .control_style(style()),
            control(
                "local-more",
                if self.inline_menu() == Menu::Actions {
                    "Close"
                } else {
                    "More"
                },
                if self.inline_menu() == Menu::Actions {
                    Command::Back
                } else {
                    Command::More(self.generation)
                },
            )
            .control_style(style())
            .button_binding(&self.more_button)
            .accessibility("More conversation actions"),
        ]
    }

    fn detail(
        &self,
        item: &Conversation,
        width: f64,
        inline_actions: Option<bool>,
        split: bool,
        short: bool,
    ) -> View<Action> {
        let narrow = width < 548.;
        let reader_width = width.floor().to_u16_saturating();
        let inset = reader_width.saturating_sub(768) / 2;
        let reader_width = reader_width - 2 * inset;
        let mut body = vec![heading("local-subject-title", &item.subject).height(28)];
        let participants = panes::participants(item);
        let mut links = vec![];
        if self.inline_menu() == Menu::None {
            let person = self.linked_person();
            if self.writable {
                let title = person.map_or("Link person", |p| p.display_name.as_str());
                links.push(
                    control("local-person", title, Command::Person)
                        .control_style(ControlStyle {
                            accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                            ..panes::plain(icons::USER_PLUS)
                        })
                        .accessibility(format!("Linked person, {title}"))
                        .width(
                            appearance::small_action_width(title, 14)
                                .saturating_add(62)
                                .min(160),
                        )
                        .enabled(!item.participants.is_empty()),
                );
            }
            if let Some(person) = person {
                links.push(
                    control(
                        "local-open-person",
                        "Open",
                        Command::OpenPerson(self.generation),
                    )
                    .control_style(ControlStyle {
                        text: appearance::theme().body,
                        centered: true,
                        ..Default::default()
                    })
                    .width(62)
                    .accessibility(format!("Open {} in People", person.display_name)),
                );
            }
        }
        if links.is_empty() {
            body.push(participants.height(22));
        } else if narrow && (!cfg!(target_os = "macos") || reader_width < 460) {
            body.push(participants.height(22));
            body.push(row(links).gap(6).height(30));
        } else {
            body.push(
                row(std::iter::once(participants).chain(links))
                    .gap(6)
                    .height(30)
                    .center_items(),
            );
        }
        if let Some(flags) = panes::flags(item) {
            body.push(flags);
        }
        body.push(panes::separator());
        if self.inline_menu() == Menu::Delete {
            body.push(heading("local-delete-title", DELETE_CONVERSATION_TITLE).height(30));
            body.push(message("local-delete-text", DELETE_CONVERSATION_DETAIL).height(52));
            body.push(
                row([
                    control("local-keep", "Keep", Command::Back),
                    control("local-confirm", "Delete", self.choice(Choice::Confirm)),
                ])
                .height(34),
            );
            body.push(spacer());
            return column(body).gap(8);
        }
        if self.inline_menu() == Menu::Person {
            let mut rows = vec![Item::new(0, "Unlinked")];
            rows.extend(
                (1..)
                    .zip(&self.data.people)
                    .map(|(id, p)| Item::new(id, p.display_name.as_str())),
            );
            let index = item
                .linked_person_id()
                .and_then(|id| self.data.people.iter().position(|p| p.id == id))
                .map_or(0, |i| i as u64 + 1);
            body.push(
                list_box(
                    "local-people",
                    "Linked person",
                    Rows::new(rows).expect("person ids"),
                    |id| command(Command::Link(id)),
                )
                .initial_selection(index)
                .active_row(index),
            );
            body.push(control("local-person-close", "Cancel", Command::Back).height(32));
            return column(body).gap(8);
        }
        if self.writable {
            if let Some(ask) = inline_actions {
                body.push(row(self.actions(item, ask)).height(32).gap(6));
            }
            if self.inline_menu() == Menu::Actions {
                let active = item.snoozed_until_ms.is_some_and(|ms| ms > now());
                let important = item.labels.iter().any(|l| l == "important");
                body.push(
                    row([
                        control(
                            "local-read",
                            if item.unread {
                                "Mark read"
                            } else {
                                "Mark unread"
                            },
                            self.choice(Choice::Read),
                        ),
                        control(
                            "local-snooze",
                            if active { "Unsnooze" } else { "Snooze 24h" },
                            self.choice(Choice::Snooze),
                        ),
                    ])
                    .height(32),
                );
                body.push(
                    row([
                        control(
                            "local-important",
                            if important {
                                "Remove importance"
                            } else {
                                "Mark important"
                            },
                            self.choice(Choice::Important),
                        ),
                        control("local-delete", "Delete", self.choice(Choice::Delete)),
                    ])
                    .height(32),
                );
            }
        }
        body.push(
            self.document
                .as_ref()
                .expect("open conversation")
                .view(item, reader_width, short)
                .padding_xy(inset, 0),
        );
        if self.writable && self.inline_menu() == Menu::None {
            body.push(panes::separator());
            let mut reply = vec![];
            let editor_height = if split { 76 } else { 90 };
            let controls_height = if narrow { 68 } else { 40 };
            reply.push(
                editor(
                    REPLY,
                    "Write a reply…",
                    self.generation,
                    &self.reply,
                    |s| command(Command::Reply(s)),
                )
                .on_blur(command(Command::Blur(self.generation)))
                .height(editor_height)
                .control_style(ControlStyle {
                    accessibility_label: Some("Reply draft".into()),
                    editor_reveal_below: controls_height,
                    ..appearance::outline(&appearance::theme(), appearance::theme().surface)
                }),
            );
            let hint = if split && !narrow {
                let controls = appearance::controls();
                row([
                    controls.kbd("local-cmd", "⌘"),
                    controls.kbd("local-return", "Enter"),
                    label("local-hint", REPLY_HINT.trim_start_matches("⌘↵ ")).control_style(
                        ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        },
                    ),
                ])
                .gap(5)
                .center_items()
            } else {
                label("local-hint", REPLY_HINT)
            };
            let mut actions = vec![];
            if narrow {
                reply.push(hint.height(20));
            } else {
                actions.push(hint);
            }
            actions.push(control("local-save", "Save draft", Command::Save).width(110));
            actions.push(
                appearance::controls()
                    .button(
                        "local-log",
                        "Log reply",
                        command(Command::Log),
                        bruhs_ui::controls::ButtonStyle::Primary,
                        appearance::theme().window,
                    )
                    .width(102)
                    .enabled(!self.reply.trim().is_empty()),
            );
            reply.push(row(actions).gap(8).height(32).center_items());
            body.push(
                column(reply)
                    .padding_xy(inset, 0)
                    .gap(8)
                    .height(editor_height + controls_height),
            );
        } else if !self.writable && !item.draft_body().is_empty() {
            body.push(message("local-read-only-draft", item.draft_body().to_owned()).height(76));
        }
        let detail = column(body).gap(8);
        if short {
            detail
                .scroll_y_fit("local-conversation-scroll")
                .scroll_label("Conversation")
        } else {
            detail
        }
    }
}

impl Sidebar {
    pub(in crate::dock::inbox) fn local_inbox_view(
        &self,
        local: &Local,
        compact: bool,
        bounds: Rect,
    ) -> View<Action> {
        let sidebar = self.visible && !compact;
        let width = bounds.width
            - if sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        let narrow = width < 600.;
        let busy = local.busy();
        const LIST_WIDTH: u16 = 292;
        let reading = local.current().is_some()
            && local.inline_menu() == Menu::None
            && !busy
            && !local.loading
            && !local.failed
            && local.import.is_none();
        let split = reading && bounds.width >= browse::SPLIT_WIDTH;
        let leading = if sidebar {
            0.
        } else {
            f64::from(self.title_inset)
        } + if compact { 50. } else { 0. };
        let header = split
            || (cfg!(target_os = "macos") && reading && local.writable && width - leading >= 508.);
        let ask = self.can_append_workspace_prompt();
        let title = if cfg!(target_os = "macos") && header && !split {
            label("local-title", "Inbox")
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    ..Default::default()
                })
                .height(20)
        } else {
            appearance::page_title("local-title", "Inbox")
        };
        let mut bar = vec![self.dock_back(compact), title];
        let chat = || button("local-chat", "Chat", action(Event::Chat)).enabled(!busy);
        if header && !split {
            bar.insert(
                1,
                button(BACK, "Back", command(Command::Back))
                    .height(32)
                    .width(32)
                    .icon(appearance::icon(icons::ARROW_LEFT, "").bytes)
                    .accessibility("Back to Inbox"),
            );
        }
        if header {
            bar.push(
                chat()
                    .height(32)
                    .width(42)
                    .icon(appearance::icon(icons::MESSAGE_SQUARE, "").bytes)
                    .accessibility("Return to chat"),
            );
        }
        if header && local.writable {
            let [ask, archive, more] = local.actions(local.current().expect("open reader"), ask);
            bar.extend([
                ask.control_style(panes::plain(icons::BOT))
                    .width(114)
                    .accessibility("Ask agent about this conversation"),
                archive
                    .control_style(action_style(ControlStyle {
                        border: Some(appearance::theme().surface),
                        radius: 7,
                        ..panes::plain(icons::ARCHIVE)
                    }))
                    .width(122),
                more.height(32)
                    .width(34)
                    .icon(appearance::icon(icons::ELLIPSIS, "").bytes)
                    .control_style(action_style(ControlStyle {
                        text: appearance::theme().body,
                        ..Default::default()
                    }))
                    .accessibility("More conversation actions"),
            ]);
        }
        let mut body = Vec::new();
        if split {
            bar.push(
                button(BACK, "Back", command(Command::Back))
                    .height(32)
                    .width(36)
                    .icon(appearance::icon(icons::CLOSE, "").bytes)
                    .accessibility("Close conversation"),
            );
        } else if !header && local.current().is_some() && !busy {
            bar.push(
                control(
                    BACK,
                    if local.inline_menu() == Menu::None {
                        "Back"
                    } else {
                        "Cancel"
                    },
                    Command::Back,
                )
                .width(74),
            );
        } else if !header && local.import.is_none() && !busy {
            let mut buttons = vec![];
            if self.dock.inbox.available() {
                buttons.push(control("local-connected", "Email", Command::Connected));
            }
            if local.writable {
                buttons.push(
                    control("local-import", "Import", Command::Import)
                        .enabled(!local.loading && !local.failed)
                        .accessibility("Import conversation"),
                );
            }
            buttons.push(
                control("local-refresh", "Refresh", Command::Refresh).enabled(!local.loading),
            );
            if narrow {
                body.push(row(buttons).gap(5).height(32));
            } else {
                bar.extend(buttons.into_iter().map(|button| button.width(85)));
            }
        }
        if header {
            body.insert(0, panes::separator());
        } else {
            bar.push(chat().width(60));
        }
        body.insert(
            0,
            row(bar)
                .gap(if header && !split { 4 } else { 8 })
                .height(if compact { 44 } else { 34 })
                .center_items(),
        );
        if let Some(error) = local.error {
            body.push(message("local-error", error).height(40));
            if local.current().is_some() {
                body.push(
                    control(
                        "local-discard",
                        "Discard edits and reload",
                        Command::Discard,
                    )
                    .height(32),
                );
            }
        }
        body.push(if busy {
            label("local-saving", "Saving conversation…")
        } else if local.loading {
            label("local-loading", INBOX_LOADING)
        } else if local.failed {
            message(
                "local-failed",
                format!("{INBOX_LOAD_FAILED}. {INBOX_LOAD_FAILED_DETAIL}"),
            )
        } else if let Some(import) = &local.import {
            import.view(local.generation, narrow)
        } else if let Some(item) = local.current() {
            let short = bounds.height < 560.;
            if split {
                row([
                    local
                        .list(true, sidebar, self.dock.inbox.available())
                        .width(LIST_WIDTH),
                    spacer().width(1).background(appearance::theme().surface),
                    local.detail(item, width - f64::from(LIST_WIDTH) - 65., None, true, short),
                ])
                .gap(16)
            } else {
                local.detail(item, width - 32., (!header).then_some(ask), false, short)
            }
        } else {
            local.list(narrow, sidebar, false)
        });
        let pane = column(body).padding_xy(16, 8).gap(8);
        let navigation = sidebar.then(|| {
            let folders = if cfg!(target_os = "macos") && reading {
                Some(
                    local
                        .folders()
                        .scroll_y("local-folders-scroll", 268)
                        .scroll_label("Inbox folders"),
                )
            } else {
                split.then(|| local.folders())
            };
            self.sidebar_with_controls(false, folders)
        });
        row(navigation.into_iter().chain([pane])).gap(0)
    }
}
