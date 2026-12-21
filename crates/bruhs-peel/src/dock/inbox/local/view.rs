use super::*;
use bruhs_models::{
    MessageSendState, DELETE_CONVERSATION_DETAIL, DELETE_CONVERSATION_TITLE, INBOX_LOADING,
    INBOX_LOAD_FAILED, INBOX_LOAD_FAILED_DETAIL, REPLY_HINT,
};
use peel::{document, editor, input, TextBuffer, TextSnapshot};

pub(super) fn transcript(row: &Conversation) -> TextSnapshot {
    let mut text = TextBuffer::default();
    let theme = appearance::theme();
    for msg in &row.messages {
        if msg.send_state == MessageSendState::Draft {
            continue;
        }
        let note = if msg.logged_locally() {
            " · Logged locally"
        } else {
            ""
        };
        text.push_styled(
            &format!(
                "{}   {}{note}\n",
                msg.sender_name,
                browse::timestamp(msg.sent_at_ms)
            ),
            theme.secondary,
        );
        text.push(&msg.body);
        text.push("\n\n");
    }
    if row.last_message().is_none() {
        text.push("Draft only");
    }
    text.snapshot().start_at_top(true)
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
        let mut rows = vec![Item::new(self.row_id, "All accounts")];
        self.accounts.clear();
        for (id, entry) in (self.row_id + 1..).zip(accounts) {
            rows.push(
                Item::new(id, entry.account.name().into_owned()).trailing(entry.unread.to_string()),
            );
            self.accounts.push(entry.account);
        }
        self.row_id += rows.len() as u64;
        self.account_rows = Rows::new(rows).expect("account ids");
        let hits = directory.matching(&self.query, self.filter, self.account.as_ref(), time);
        self.count = hits.len();
        self.page = InboxDirectory::page_start(self.count, self.page) / INBOX_PAGE_SIZE;
        let cards = directory.page(&hits, self.page);
        self.ids = cards.iter().map(|c| c.id.clone()).collect();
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
                .footer(browse::timestamp(c.message_at_ms), None)
                .trailing(status)
        }))
        .expect("conversation ids");
        self.row_id += self.ids.len() as u64;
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
    }

    fn accounts_view(&self) -> View<Action> {
        let index = self
            .account
            .as_ref()
            .and_then(|a| self.accounts.iter().position(|item| a == item))
            .map_or(0, |i| i + 1);
        let mut view = list_box(
            "local-accounts",
            "Accounts",
            self.account_rows.clone(),
            |id| command(Command::Account(id)),
        );
        if let Some(entry) = self.account_rows.items().get(index) {
            view = view.initial_selection(entry.id).active_row(entry.id);
        }
        view
    }

    pub(in crate::dock::inbox) fn sidebar(&self) -> View<Action> {
        let counts = self
            .data
            .directory
            .as_ref()
            .map(|d| d.counts(self.account.as_ref(), now()))
            .unwrap_or_default();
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
            if self.selected.is_none() && self.import.is_none() && self.pending.is_none() {
                self.accounts_view()
            } else if self.current().is_some()
                && self.pending.is_none()
                && self.menu == Menu::None
                && !self.loading
                && !self.failed
            {
                let mut list = list_box(
                    "local-neighbours",
                    "Local conversations",
                    self.rows.clone(),
                    |id| command(Command::Open(id)),
                );
                if let Some(i) = self
                    .ids
                    .iter()
                    .position(|id| self.selected.as_ref() == Some(id))
                {
                    let key = self.rows.items()[i].id;
                    list = list.initial_selection(key).active_row(key);
                }
                list
            } else {
                spacer()
            },
        ])
        .gap(6)
    }

    fn list(&self, narrow: bool, sidebar: bool) -> View<Action> {
        let mut body = vec![input(QUERY, "Search conversations", &self.query, |s| {
            command(Command::Query(s))
        })
        .navigates(LIST)];
        body.extend(tabs(
            InboxFilter::ALL
                .into_iter()
                .zip([
                    "local-inbox",
                    "local-unread",
                    "local-snoozed",
                    "local-archived",
                    "local-all",
                ])
                .map(|(filter, key)| {
                    tab(
                        key,
                        filter.label(),
                        Command::Filter(filter),
                        "local-filters",
                        self.filter == filter,
                    )
                })
                .collect(),
            narrow,
        ));
        if !sidebar && self.accounts.len() > 1 {
            body.push(self.accounts_view().height(74));
        }
        if self.ids.is_empty() {
            body.push(message(
                "local-empty",
                if self.query.is_empty() {
                    self.filter.empty_message()
                } else {
                    "No matching conversations."
                },
            ));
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

    fn detail(&self, item: &Conversation, narrow: bool, ask: bool) -> View<Action> {
        let mut body = vec![heading("local-subject-title", &item.subject).height(28)];
        let participants = label("local-participants", item.source_and_participants());
        let mut links = vec![];
        if self.menu == Menu::None {
            let person = self.linked_person();
            if self.writable {
                let title = person.map_or("Link person", |p| p.display_name.as_str());
                links.push(
                    control("local-person", title, Command::Person)
                        .width(137)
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
                    .width(62)
                    .accessibility(format!("Open {} in People", person.display_name)),
                );
            }
        }
        if links.is_empty() {
            body.push(participants.height(22));
        } else if narrow {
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
        if self.menu == Menu::Delete {
            body.push(heading("local-delete-title", DELETE_CONVERSATION_TITLE).height(30));
            body.push(message("local-delete-text", DELETE_CONVERSATION_DETAIL).height(52));
            body.push(
                row([
                    control("local-keep", "Keep", Command::Back),
                    control("local-confirm", "Delete", Command::Confirm),
                ])
                .height(34),
            );
            body.push(spacer());
            return column(body).gap(8);
        }
        if self.menu == Menu::Person {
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
            let bar = vec![
                control(
                    "local-archive",
                    if item.archived {
                        "Unarchive"
                    } else {
                        "Archive"
                    },
                    Command::Archive,
                ),
                control("local-ask", "Ask agent", Command::Ask).enabled(ask),
                control(
                    "local-more",
                    if self.menu == Menu::Actions {
                        "Close"
                    } else {
                        "More"
                    },
                    if self.menu == Menu::Actions {
                        Command::Back
                    } else {
                        Command::More
                    },
                ),
            ];
            body.push(row(bar).height(32).gap(6));
            if self.menu == Menu::Actions {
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
                            Command::Read,
                        ),
                        control(
                            "local-snooze",
                            if active { "Unsnooze" } else { "Snooze 24h" },
                            Command::Snooze,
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
                            Command::Important,
                        ),
                        control("local-delete", "Delete", Command::Delete),
                    ])
                    .height(32),
                );
            }
        }
        body.push(document(
            "local-transcript",
            "Conversation messages",
            self.document.clone().expect("open conversation"),
        ));
        if self.writable && self.menu == Menu::None {
            body.push(
                editor(REPLY, "Reply draft", self.generation, &self.reply, |s| {
                    command(Command::Reply(s))
                })
                .height(90)
                .control_style(appearance::outline(
                    &appearance::theme(),
                    appearance::theme().surface,
                )),
            );
            let hint = label("local-hint", REPLY_HINT);
            let mut actions = vec![];
            if narrow {
                body.push(hint.height(20));
            } else {
                actions.push(hint);
            }
            actions.push(control("local-save", "Save draft", Command::Save).width(110));
            actions.push(
                control("local-log", "Log reply", Command::Log)
                    .width(110)
                    .enabled(!self.reply.trim().is_empty()),
            );
            body.push(row(actions).gap(8).height(32).center_items());
        } else if !self.writable && !item.draft_body().is_empty() {
            body.push(message(
                "local-read-only-draft",
                item.draft_body().to_owned(),
            ));
        }
        column(body).gap(7)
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
        let busy = local.pending.is_some();
        let mut bar = vec![self.dock_back(compact), heading("local-title", "Inbox")];
        let mut body = Vec::new();
        if local.current().is_some() && !busy {
            bar.push(
                control(
                    BACK,
                    if local.menu == Menu::None {
                        "Back"
                    } else {
                        "Cancel"
                    },
                    Command::Back,
                )
                .width(74),
            );
        } else if local.import.is_none() && !busy {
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
        bar.push(
            button("local-chat", "Chat", action(Event::Chat))
                .width(60)
                .enabled(!busy),
        );
        body.insert(
            0,
            row(bar)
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
            local.detail(item, narrow, self.can_append_workspace_prompt())
        } else {
            local.list(narrow, sidebar)
        });
        let pane = column(body).padding_xy(16, 8).gap(8);
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
