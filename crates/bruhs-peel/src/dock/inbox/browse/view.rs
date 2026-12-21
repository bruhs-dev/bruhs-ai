use super::*;
use bruhs_models::mail::{attachment_file_name, format_mail_addresses};
use bruhs_ui::{calendar, clock_format};
use peel::{document, input, TextBuffer};

fn subject(value: &str) -> &str {
    if value.trim().is_empty() {
        "No subject"
    } else {
        value
    }
}

pub(in crate::dock::inbox) fn timestamp(ms: i64) -> String {
    calendar::wall_clock_from_instant(ms, calendar::local_offset_minutes_east).map_or_else(
        || "Unknown date".into(),
        |date| {
            format!(
                "{}  {}",
                date.format("%b %-d, %Y"),
                date.format(clock_format::pattern())
            )
        },
    )
}

fn card_date(ms: i64, today: calendar::Date) -> String {
    let Some(at) = calendar::wall_clock_from_instant(ms, calendar::local_offset_minutes_east)
    else {
        return "Unknown date".into();
    };
    let date = at.date();
    match today.unix_days() - date.unix_days() {
        0 => at.format(clock_format::pattern()).to_string(),
        1 => "Yesterday".into(),
        2..=6 => date.format("%a").to_string(),
        _ if date.year() == today.year() => date.format("%b %-d").to_string(),
        _ => date.format("%b %-d, %Y").to_string(),
    }
}

fn one_line(value: &str) -> String {
    value.replace("\r\n", "\n").replace(['\r', '\n'], " ")
}

impl Browse {
    pub(super) fn rebuild_accounts(&mut self) {
        let mailboxes = &self.snapshot.as_ref().expect("loaded snapshot").mailboxes;
        let start = self.next_id;
        self.next_id += mailboxes.len() as u64 + 1;
        self.account_rows(start);
    }

    pub(super) fn account_rows(&mut self, start: u64) {
        let mailboxes = &self.snapshot.as_ref().expect("loaded snapshot").mailboxes;
        self.accounts = Rows::new((start..).zip(mailboxes).map(|(id, mailbox)| {
            let label = if mailbox.account_label.is_empty() {
                mailbox.provider.name()
            } else {
                &mailbox.account_label
            };
            Item::new(id, label).detail(format!(
                "{} · {} threads",
                mailbox.provider.name(),
                mailbox.threads
            ))
        }))
        .expect("unique saved accounts");
    }

    pub(super) fn rebuild_rows(&mut self, page: &MailThreadsPage) {
        let previous: std::collections::HashMap<_, _> = self
            .page
            .iter()
            .flat_map(|p| &p.rows)
            .zip(self.rows.items())
            .map(|(row, item)| (row.external_id.as_str(), item.id))
            .collect();
        let mut used = std::collections::HashSet::new();
        let today = calendar::now().date();
        self.rows = Rows::new(page.rows.iter().map(|thread| {
            let id = previous
                .get(thread.external_id.as_str())
                .copied()
                .filter(|id| used.insert(*id))
                .unwrap_or_else(|| {
                    self.next_id += 1;
                    self.next_id - 1
                });
            let card = &thread.card;
            let mut sender = one_line(&card.sender);
            if card.unread {
                sender.insert_str(0, "Unread · ");
            }
            Item::new(id, sender)
                .emphasized(card.unread)
                .detail(one_line(subject(&card.subject)))
                .footer_lead(one_line(&card.preview))
                .footer(card_date(card.message_at_ms, today), None)
        }))
        .expect("unique mail rows")
        .with_row_tab_stops();
    }

    pub(super) fn detail(&self) -> Option<&bruhs_models::mail::MailMessageDetail> {
        Self::matching_detail(self.thread.as_ref()?, self.index)
    }

    pub(super) fn matching_detail(
        thread: &ConnectedMailThread,
        index: usize,
    ) -> Option<&bruhs_models::mail::MailMessageDetail> {
        let messages = &thread.conversation.messages;
        let id = &messages.get(index)?.id;
        if id.trim().is_empty() || messages.iter().filter(|m| m.id == *id).count() != 1 {
            return None;
        }
        let mut matches = thread
            .connected_mail
            .messages
            .iter()
            .filter(|m| m.id == *id);
        let detail = matches.next()?;
        matches.next().is_none().then_some(detail)
    }

    pub(super) fn show_message(&mut self) {
        self.reply_scope = self.next_id;
        self.next_id += 1;
        self.copied = None;
        self.document = None;
        let Some(thread) = &self.thread else { return };
        let Some(message) = thread.conversation.messages.get(self.index) else {
            return;
        };
        let mut text = TextBuffer::default();
        text.push(&timestamp(message.sent_at_ms));
        if let Some(detail) = self.detail() {
            let envelope = &detail.envelope;
            for (field, values) in [
                ("From", &envelope.from),
                ("Reply to", &envelope.reply_to),
                ("To", &envelope.to),
                ("Cc", &envelope.cc),
            ] {
                if !values.is_empty() {
                    text.push(&format!("\n{field}: {}", format_mail_addresses(values)));
                }
            }
            for attachment in &detail.attachments {
                text.push(&format!(
                    "\nAttachment: {} ({} bytes)",
                    attachment_file_name(&attachment.file_name),
                    attachment.size_bytes
                ));
            }
        }
        text.push("\n\n");
        text.push(&message.body);
        self.document = Some(text.snapshot().start_at_top(true));
    }

    fn accounts(&self) -> View<Action> {
        let Some(selected) = self.accounts.items().get(self.account) else {
            return spacer();
        };
        list_box(
            "mail-accounts",
            "Saved mail accounts",
            self.accounts.clone(),
            |id| change(Change::Account(id)),
        )
        .initial_selection(selected.id)
        .active_row(selected.id)
    }

    fn status(&self) -> Option<View<Action>> {
        if let Some(error) = &self.error {
            return Some(
                row([
                    message("mail-error", error),
                    button("mail-retry", "Retry", change(Change::Retry))
                        .width(72)
                        .height(32),
                ])
                .center_items()
                .height(76),
            );
        }
        self.request.as_ref().map(|request| {
            label(
                "mail-loading",
                match request {
                    InboxRequest::Mailboxes => "Loading saved accounts…",
                    InboxRequest::Thread { .. } => "Loading saved thread…",
                    _ => "Loading saved email…",
                },
            )
            .height(32)
        })
    }

    fn reader(&self, narrow: bool) -> View<Action> {
        let mut body = vec![row([
            button(BACK, "Back to email", change(Change::Back)).width(120),
            self.removed_notice(narrow),
        ])
        .height(34)];
        if let Some(status) = self.status() {
            body.push(status);
        } else if let Some(thread) = &self.thread {
            body.push(heading("mail-subject", subject(&thread.conversation.subject)).height(36));
            if let Some(text) = &self.document {
                let count = thread.conversation.messages.len();
                body.push(
                    row([
                        button(
                            "mail-older",
                            if narrow { "Older" } else { "Older message" },
                            change(Change::Message(false)),
                        )
                        .enabled(self.index > 0),
                        label(
                            "mail-position",
                            format!("Message {} of {count}", self.index + 1),
                        )
                        .width(124),
                        button(
                            "mail-newer",
                            if narrow { "Newer" } else { "Newer message" },
                            change(Change::Message(true)),
                        )
                        .enabled(self.index + 1 < count),
                    ])
                    .height(34)
                    .center_items(),
                );
                body.push(document("mail-body", "Saved message", text.clone()));
                body.push(
                    row([
                        button("mail-copy", "Copy message text", change(Change::Copy)).width(154),
                        label(
                            "mail-copy-result",
                            match self.copied {
                                Some(true) => "Copied",
                                Some(false) => "Couldn’t copy",
                                None => "Saved plain text",
                            },
                        ),
                    ])
                    .height(32)
                    .center_items(),
                );
            } else {
                body.push(label(
                    "mail-thread-empty",
                    "This thread has no saved messages.",
                ));
            }
        }
        column(body).gap(8)
    }

    fn browse_controls(&self, body: &mut Vec<View<Action>>, narrow: bool) {
        if self.mailbox().is_some() {
            body.push(
                row([
                    input(
                        QUERY,
                        "Search people, subjects, and messages…",
                        &self.query,
                        |q| change(Change::Query(q)),
                    )
                    .control_style(ControlStyle {
                        accessibility_label: Some("Search email".into()),
                        ..Default::default()
                    })
                    .on_submit(change(Change::Search)),
                    button("mail-search", "Search", change(Change::Search)).width(72),
                ]
                .into_iter()
                .chain(self.new_mail()))
                .height(34),
            );
            let filters = [
                "mail-inbox",
                "mail-unread",
                "mail-snoozed",
                "mail-archived",
                "mail-all",
            ];
            let theme = appearance::theme();
            let tabs: Vec<_> = filters.into_iter().zip(InboxFilter::ALL).collect();
            for group in tabs.chunks(if narrow { 3 } else { 5 }) {
                let tabs = row(group.iter().map(|&(key, filter)| {
                    let active = self.filter == filter;
                    button(key, filter.label(), change(Change::Filter(filter)))
                        .focus_group("mail-filters")
                        .control_style(ControlStyle {
                            text: appearance::small_action(),
                            fill: active.then_some(theme.selection),
                            accessibility_label: active
                                .then(|| format!("{}, selected", filter.label())),
                            ..appearance::outline(
                                &theme,
                                if active {
                                    theme.selection
                                } else {
                                    theme.surface
                                },
                            )
                        })
                }))
                .gap(4)
                .height(32);
                body.push(if narrow { tabs } else { tabs.width(439) });
            }
        }
    }

    fn list(&self) -> View<Action> {
        let mut body = vec![];
        if let Some(status) = self.status().filter(|_| self.selected.is_none()) {
            body.push(status);
        } else if let Some(page) = &self.page {
            if page.rows.is_empty() {
                body.push(message(
                    "mail-empty",
                    if self.applied.trim().is_empty() {
                        self.filter.empty_message()
                    } else {
                        "No matching email. Try another search or choose All."
                    },
                ));
            } else {
                let mut list = list_box(THREADS, "Saved conversations", self.rows.clone(), |id| {
                    change(Change::Open(id))
                });
                if let Some(index) = self
                    .selected
                    .as_ref()
                    .and_then(|id| page.rows.iter().position(|row| &row.external_id == id))
                {
                    list = list.initial_selection(self.rows.items()[index].id);
                }
                if page.page == 0 && self.applied.is_empty() {
                    list = list.on_rows_above(|id, count| {
                        change(Change::Live(live::Event::Above(id, count)))
                    });
                }
                body.push(list);
                let end = Self::end(page);
                let start = end.saturating_sub(page.rows.len() as u64).saturating_add(1);
                body.push(
                    row([
                        button("mail-previous", "Previous", change(Change::Page(false)))
                            .width(84)
                            .enabled(self.turn_page(false).is_some()),
                        label(
                            "mail-count",
                            format!("{start} to {end} of {}", page.total_matches),
                        ),
                        button("mail-next", "Next", change(Change::Page(true)))
                            .width(64)
                            .enabled(self.turn_page(true).is_some()),
                    ])
                    .height(34)
                    .center_items(),
                );
            }
        } else {
            body.push(message("mail-empty", "No saved mail. Connect Gmail or Outlook in Accounts, then sync mail on the server."));
        }
        column(body).gap(8)
    }
}

impl Inbox {
    pub(crate) fn sidebar(&self) -> View<Action> {
        if let Some(local) = &self.local {
            return local.sidebar();
        }
        column([
            heading("mail-account-title", "Saved accounts").height(32),
            self.browse.accounts(),
        ])
    }
}

impl Sidebar {
    pub(crate) fn inbox_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        if let Some(local) = &self.dock.inbox.local {
            return self.local_inbox_view(local, compact, bounds);
        }
        if let Some(composer) = &self.dock.inbox.composer {
            return composer.view(bounds.width < 530.);
        }
        let browse = &self.dock.inbox.browse;
        let sidebar = self.visible && !compact;
        let width = bounds.width
            - if sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        let narrow = width < 510.;
        let settings = button("mail-settings", "Accounts", open("mail-settings")).width(96);
        let refresh = button(REFRESH, "Refresh", change(Change::Refresh)).width(82);
        let mut header = vec![self.dock_back(compact), heading("mail-title", "Inbox")];
        if self.dock.library.available() {
            header.push(
                button(
                    "mail-local",
                    "Local",
                    edit(Edit::Local(local::Command::Local)),
                )
                .width(62),
            );
        }
        let mut parts = Vec::new();
        if narrow {
            parts.push(row([settings, spacer(), refresh]).height(32));
        } else {
            header.extend([settings, refresh]);
        }
        header.push(button("mail-chat", "Chat", action(Event::Chat)).width(56));
        parts.insert(
            0,
            row(header)
                .height(if compact { 44 } else { 32 })
                .center_items(),
        );
        if !sidebar && browse.mailbox().is_some() {
            parts.push(
                browse
                    .accounts()
                    .height(if browse.accounts.items().len() > 1 {
                        92
                    } else {
                        48
                    }),
            );
        }
        let wide = bounds.width >= SPLIT_WIDTH;
        let split = wide && browse.selected.is_some();
        if wide && browse.mailbox().is_some() {
            let mut compose = vec![];
            browse.compose_controls(&mut compose, false);
            parts.push(
                row([
                    column(compose).width(218),
                    browse.live_warning().unwrap_or_else(spacer),
                ])
                .height(32),
            );
        } else if let Some(warning) = browse.live_warning() {
            parts.push(warning.height(36));
        }
        if split || browse.selected.is_none() {
            browse.browse_controls(&mut parts, narrow);
        }
        if split {
            parts.push(row([browse.list().width(320), browse.reader(width < 860.)]).gap(16));
        } else if browse.selected.is_some() {
            parts.push(browse.reader(narrow));
        } else {
            parts.push(browse.list());
        }
        if split {
            let mut right = vec![];
            browse.compose_controls(&mut right, true);
            parts.push(row([spacer().width(320), column(right)]).gap(16).height(32));
        } else if !wide {
            browse.compose_controls(&mut parts, browse.selected.is_some());
        }
        browse.operation_controls(&mut parts, width < 780.);
        let pane = column(parts).gap(8).padding_xy(16, 6);
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
