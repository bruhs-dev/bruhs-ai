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

pub(in crate::dock::inbox) fn card_date(ms: i64, today: calendar::Date, with_time: bool) -> String {
    let Some(at) = calendar::wall_clock_from_instant(ms, calendar::local_offset_minutes_east)
    else {
        return "Unknown date".into();
    };
    let date = at.date();
    let day = match today.unix_days() - date.unix_days() {
        0 => return at.format(clock_format::pattern()).to_string(),
        1 => "Yesterday".into(),
        2..=6 => date.format("%a").to_string(),
        _ if date.year() == today.year() => date.format("%b %-d").to_string(),
        _ => date.format("%b %-d, %Y").to_string(),
    };
    if with_time {
        format!("{day}, {}", at.format(clock_format::pattern()))
    } else {
        day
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
        let theme = appearance::theme();
        let border = bruhs_ui::controls::overlay(
            theme.window,
            theme.body.foreground.unwrap_or(theme.surface),
            10,
        );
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
                .footer(card_date(card.message_at_ms, today, false), None)
        }))
        .expect("unique mail rows")
        .with_cells(90, chrome::card)
        .with_cards(peel::CardStyle {
            fill: theme.window,
            ring: border,
            divider: border,
            radius: 0,
            max_width: 0,
            margin: 0,
        })
        .with_full_width_cells()
        .with_selection(peel::SelectionStyle {
            fill: bruhs_ui::controls::overlay(theme.window, theme.selection, 48),
            radius: 0,
        })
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
        let mut headers = Vec::new();
        if let Some(detail) = self.detail() {
            let envelope = &detail.envelope;
            for (field, values) in [
                ("From", &envelope.from),
                ("Reply to", &envelope.reply_to),
                ("To", &envelope.to),
                ("Cc", &envelope.cc),
            ] {
                if !values.is_empty() {
                    headers.push(format!("{field}: {}", format_mail_addresses(values)));
                }
            }
            for attachment in &detail.attachments {
                headers.push(format!(
                    "Attachment: {} ({} bytes)",
                    attachment_file_name(&attachment.file_name),
                    attachment.size_bytes
                ));
            }
        }
        if !headers.is_empty() {
            text.push_styled(&headers.join("\n\n"), appearance::small_label());
            text.push("\n\n\n");
        }
        let theme = appearance::theme();
        text.set_paragraph(Some(peel::Paragraph {
            inset: 16,
            end_inset: 16,
            line_height: 20,
            decoration: Some(peel::TextDecoration::Background {
                color: theme.surface,
                radius: 8,
                padding_x: 15,
                padding_y: 14,
                border: Some(bruhs_ui::controls::overlay(
                    theme.surface,
                    theme.body.foreground.unwrap_or(theme.window),
                    8,
                )),
            }),
            ..Default::default()
        }));
        text.push_styled(&message.body, theme.body);
        self.document = Some(text.snapshot().start_at_top(true));
    }

    pub(super) fn accounts(&self) -> View<Action> {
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

    fn reader(&self, narrow: bool, scrolling_actions: bool) -> View<Action> {
        let mut body = vec![
            self.removed_notice(narrow)
                .height(if narrow { 24 } else { 34 }),
            button(BACK, "Back to email", change(Change::Back))
                .control_style(chrome::plain())
                .height(32),
        ];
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
                        .control_style(chrome::plain())
                        .width(if narrow { 68 } else { 134 })
                        .enabled(self.index > 0),
                        label(
                            "mail-position",
                            format!("Message {} of {count}", self.index + 1),
                        )
                        .control_style(ControlStyle {
                            text: appearance::small_label(),
                            centered: true,
                            ..Default::default()
                        }),
                        button(
                            "mail-newer",
                            if narrow { "Newer" } else { "Newer message" },
                            change(Change::Message(true)),
                        )
                        .control_style(chrome::plain())
                        .width(if narrow { 68 } else { 134 })
                        .enabled(self.index + 1 < count),
                    ])
                    .height(34)
                    .center_items(),
                );
                let message = &thread.conversation.messages[self.index];
                body.push(
                    chrome::hint(
                        "mail-date",
                        card_date(message.sent_at_ms, calendar::now().date(), true),
                    )
                    .accessibility(timestamp(message.sent_at_ms))
                    .height(22),
                );
                let copy = button("mail-copy", "Copy message text", change(Change::Copy))
                    .control_style(chrome::plain());
                if let Some(copied) = self.copied {
                    body.push(
                        row([
                            copy,
                            chrome::hint(
                                "mail-copy-result",
                                if copied { "Copied" } else { "Couldn’t copy" },
                            )
                            .width(115),
                        ])
                        .height(32),
                    );
                } else {
                    body.push(copy.height(32));
                }
                let mut document = document("mail-body", "Saved message", text.clone())
                    .control_style(ControlStyle {
                        text: appearance::theme().body,
                        fill: Some(appearance::theme().window),
                        text_padding: Some((0, 6)),
                        ..Default::default()
                    });
                if scrolling_actions {
                    let mut controls = Vec::new();
                    self.compose_controls(&mut controls, true);
                    self.operation_controls(&mut controls, false, true);
                    let height = if controls.len() == 2 { 72 } else { 32 };
                    document = document.scroll_footer(column(controls), height);
                }
                body.push(document);
            } else {
                body.push(label(
                    "mail-thread-empty",
                    "This thread has no saved messages.",
                ));
            }
        }
        column(body).gap(if narrow { 8 } else { 12 })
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
                        ..appearance::field_style(false, None)
                    })
                    .on_submit(change(Change::Search)),
                    button("mail-search", "Search", change(Change::Search))
                        .control_style(chrome::plain())
                        .width(76),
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
                    let tab = button(key, filter.label(), change(Change::Filter(filter)))
                        .focus_group("mail-filters")
                        .control_style(ControlStyle {
                            text: if active {
                                chrome::plain().text
                            } else {
                                appearance::small_action()
                            },
                            accessibility_label: active
                                .then(|| format!("{}, selected", filter.label())),
                            centered: true,
                            ..Default::default()
                        });
                    let tab = if narrow {
                        tab
                    } else {
                        tab.width(appearance::small_action_width(filter.label(), 13) + 18)
                    };
                    if active {
                        tab.background(theme.selection).corner_radius(5)
                    } else {
                        tab
                    }
                }))
                .gap(2)
                .height(32)
                .padding(3)
                .background(theme.surface)
                .corner_radius(8);
                let width = group
                    .iter()
                    .map(|(_, filter)| appearance::small_action_width(filter.label(), 13) + 18)
                    .sum::<u16>()
                    + 14;
                body.push(if narrow { tabs } else { tabs.width(width) });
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
                if let Some(marker) = self.arrival_marker() {
                    list = peel::overlay(
                        list,
                        column([
                            spacer().height(8),
                            row([spacer(), marker, spacer()]).height(28),
                            spacer(),
                        ])
                        .gap(0),
                    );
                }
                body.push(list.background(appearance::theme().window));
                if page.total_matches <= INBOX_PAGE_SIZE as u64 && page.page == 0 {
                    return column(body).gap(8);
                }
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
        self.browse.folders(self.composer.as_ref())
    }
}

impl Sidebar {
    pub(crate) fn inbox_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        if let Some(local) = &self.dock.inbox.local {
            return self.local_inbox_view(local, compact, bounds);
        }
        let browse = &self.dock.inbox.browse;
        let sidebar = self.visible && !compact;
        let width = bounds.width
            - if sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        if let Some(composer) = &self.dock.inbox.composer {
            let pane = column([
                row([self.dock_back(compact), spacer()])
                    .padding_xy(12, 0)
                    .height(if compact { 44 } else { 42 }),
                spacer().height(1).background(appearance::theme().surface),
                composer.view(width, bounds.height),
            ])
            .gap(0);
            return row(sidebar
                .then(|| self.sidebar(false))
                .into_iter()
                .chain([pane]))
            .gap(0);
        }
        let narrow = width < 510.;
        let wide = bounds.width >= SPLIT_WIDTH;
        let split = wide && browse.selected.is_some();
        let local = self.dock.library.available();
        let mut parts = vec![];
        let mut header = vec![self.dock_back(compact)];
        if wide {
            header.push(spacer());
        } else {
            let settings = button("mail-settings", "Accounts", open("mail-settings")).width(96);
            let refresh = button(REFRESH, "Refresh", change(Change::Refresh)).width(82);
            header.push(appearance::page_title("mail-title", "Email"));
            if local {
                header.push(
                    button(
                        "mail-local",
                        "Local",
                        edit(Edit::Local(local::Command::Local)),
                    )
                    .width(62),
                );
            }
            if narrow {
                parts.push(row([settings, spacer(), refresh]).height(32));
            } else {
                header.extend([settings, refresh]);
            }
        }
        header.push(
            button("mail-chat", "Chat", action(Event::Chat))
                .control_style(chrome::plain())
                .width(56),
        );
        parts.insert(
            0,
            row(header)
                .height(if compact {
                    44
                } else if wide && bounds.height >= 800. {
                    26
                } else {
                    32
                })
                .center_items(),
        );
        if wide {
            if bounds.height >= 800. {
                parts.push(spacer().height(1).background(appearance::theme().surface));
            }
            browse.header(&mut parts, local, width);
        } else if browse.mailbox().is_some() {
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
        let scrolling_actions = split && browse.scrolling_actions();
        if split {
            parts.push(
                row([
                    browse.list().width(320),
                    spacer().width(1).background(appearance::theme().surface),
                    browse.reader(width < 860., scrolling_actions),
                ])
                .gap(16),
            );
        } else if browse.selected.is_some() {
            parts.push(browse.reader(narrow, false));
        } else {
            parts.push(browse.list());
        }
        if split && !scrolling_actions {
            let mut right = vec![];
            browse.compose_controls(&mut right, true);
            parts.push(row([spacer().width(320), column(right)]).gap(16).height(32));
        } else if !wide {
            browse.compose_controls(&mut parts, browse.selected.is_some());
        }
        if !scrolling_actions {
            browse.operation_controls(&mut parts, width < 780., wide);
        }
        let pane = column(parts)
            .gap(if wide && bounds.height >= 800. { 12 } else { 8 })
            .padding_xy(16, 6);
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
