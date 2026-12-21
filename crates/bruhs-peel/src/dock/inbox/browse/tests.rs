use super::*;
use bruhs_models::{
    connections::ServiceProvider::{self, Gmail, Outlook},
    mail::*,
    InboxConversation, InboxMessage, InboxSource,
};
use peel::{Control, Input, Session};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) const NEWEST: &str = "Newest body <script>not HTML</script>";
const OLDER: &str = "Older saved body";

pub(super) fn accounts(host: &str, ids: &[&str]) -> InboxData {
    let mailboxes = ids
        .iter()
        .map(|id| MailboxSummary {
            mailbox_id: (*id).into(),
            provider: provider(id),
            last_connection_id: "old-generation".into(),
            account_label: format!("{id}@example.test"),
            revision: 1,
            threads: 101,
            drafts: 0,
        })
        .collect();
    InboxData {
        mailboxes: Some(Arc::new(MailboxesSnapshot {
            host_id: host.into(),
            mailboxes,
        })),
        ..Default::default()
    }
}

fn provider(mailbox: &str) -> ServiceProvider {
    if mailbox == "a" {
        Gmail
    } else {
        Outlook
    }
}

fn thread(mailbox: &str, external: &str) -> ConnectedMailThread {
    let mut conversation =
        InboxConversation::new(InboxSource::Email, "Native mail fixture", vec![], 1);
    conversation.id = "canonical-thread".into();
    conversation.receive(InboxMessage::incoming("Zoë", OLDER, 2));
    conversation.receive(InboxMessage::incoming("Zoë", NEWEST, 3));
    let messages = conversation
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| MailMessageDetail {
            id: m.id.clone(),
            external_id: format!("message-{i}"),
            label_ids: vec!["INBOX".into()],
            envelope: MailEnvelope {
                from: vec![MailAddress {
                    name: "Zoë".into(),
                    address: "zoe@example.test".into(),
                }],
                to: vec![MailAddress {
                    name: String::new(),
                    address: "you@example.test".into(),
                }],
                ..Default::default()
            },
            attachments: vec![],
            body_from_html: false,
        })
        .collect();
    ConnectedMailThread {
        conversation,
        connected_mail: ConnectedMailMetadata {
            provider: provider(mailbox),
            mailbox_id: mailbox.into(),
            external_thread_id: external.into(),
            messages,
        },
    }
}

pub(super) fn answer(request: InboxRequest) -> InboxData {
    match request {
        InboxRequest::Mailboxes => accounts("host", &["a", "b"]),
        InboxRequest::Browse {
            host,
            mailbox,
            page,
            query,
            filter,
        } => {
            let empty = query == "none" || filter == InboxFilter::Snoozed;
            let t = thread(&mailbox, "item");
            let card = connected_mail_card(&t.conversation, &t.connected_mail);
            let count = if empty {
                0
            } else if page == 0 {
                INBOX_PAGE_SIZE
            } else {
                1
            };
            let rows = (0..count)
                .map(|i| MailThreadRow {
                    external_id: format!("external-{page}-{i}"),
                    card: card.clone(),
                })
                .collect();
            InboxData {
                page: Some(Arc::new(MailThreadsPage {
                    host_id: host,
                    mailbox_id: mailbox,
                    revision: 2,
                    page,
                    total_matches: if empty { 0 } else { 101 },
                    rows,
                })),
                ..Default::default()
            }
        }
        InboxRequest::Thread {
            mailbox, external, ..
        } => InboxData {
            thread: Some(Arc::new(thread(&mailbox, &external))),
            ..Default::default()
        },
        _ => panic!("Saved mail must not require a local connection or a write"),
    }
}

pub(super) fn desktop(reply: impl Fn(InboxRequest) -> InboxData + 'static) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(move |request| {
        std::future::ready(reply(request))
    }));
    let mut ui = Session::new(model, 1280., 760.);
    assert!(ui.input("draft", Input::Edit("preserve this".into())));
    ui
}

pub(super) fn launch(ui: &mut Session<Sidebar>) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(9)));
    assert_eq!(ui.take_focus(), Some(REFRESH));
    assert!(ui.node("mail-loading").is_some());
    ui.poll_local(|| {});
    ui.poll_local(|| {});
}

pub(super) fn items(ui: &Session<Sidebar>, key: Key) -> &[Item] {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!("Expected {key} list")
    };
    rows.items()
}

pub(super) fn body(ui: &Session<Sidebar>) -> &TextSnapshot {
    let Control::Document { text, actions, .. } = &ui.node("mail-body").unwrap().control else {
        panic!("Expected a plain-text reader")
    };
    assert!(actions.is_empty());
    text
}

#[test]
fn connected_inbox_saved_mail_opens_the_external_id_and_returns_to_the_same_row_and_draft() {
    let calls = Rc::new(RefCell::new(vec![]));
    let requests = calls.clone();
    let mut ui = desktop(move |r| {
        requests.borrow_mut().push(r.clone());
        answer(r)
    });
    launch(&mut ui);
    assert!(ui.node("mail-account-1").is_some() && ui.node("mail-account-2").is_some());
    assert!(ui.node("mail-account-3").is_none());
    let item = &items(&ui, THREADS)[41];
    assert!(item.label.contains("Zoë"));
    assert_eq!(item.footer_lead.as_deref(), Some(NEWEST));
    assert!(
        item.trailing.is_none(),
        "The short status slot clips full mail timestamps"
    );
    assert!(item.footer.is_some());
    let id = item.id;
    assert!(ui.input(THREADS, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(THREADS));
    assert!(ui.node("mail-loading").is_some());
    ui.poll_local(|| {});
    assert!(body(&ui).text().contains("Zoë <zoe@example.test>"));
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(!ui.input("mail-newer", Input::Activate));
    assert!(ui.input("mail-older", Input::Activate));
    assert!(body(&ui).text().ends_with(OLDER));
    ui.set_clipboard_writer(|text| text == OLDER);
    assert!(ui.input("mail-copy", Input::Activate));
    assert_eq!(
        ui.node("mail-copy-result").unwrap().control.name(),
        "Copied"
    );
    assert!(ui.input("mail-newer", Input::Activate));
    assert!(body(&ui).text().ends_with(NEWEST));
    ui.resize(390., 700.);
    assert!(ui.node("mail-body").unwrap().bounds.height > 100.);
    assert!(ui.input(BACK, Input::Activate));
    assert_eq!(ui.take_focus(), Some(THREADS));
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(id));
    assert_eq!(calls.borrow().len(), 3);
    assert_eq!(
        calls.borrow()[2],
        InboxRequest::Thread {
            host: "host".into(),
            mailbox: "a".into(),
            external: "external-0-41".into()
        }
    );
    assert!(ui.input("mail-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "preserve this"
    );
    assert!(ui.model().dock.inbox.browse.page.is_none());
}

#[test]
fn connected_inbox_palette_filters_pages_and_scopes_each_account() {
    let mut ui = desktop(answer);
    assert!(ui.input("palette", Input::Activate));
    assert!(ui.input("command-query", Input::Edit("Inbox".into())));
    assert!(ui.input("command-query", Input::Activate));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    let old = items(&ui, THREADS)[0].id;
    assert!(ui.input("mail-account-2", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input(QUERY, Input::Edit("Zoë".into())));
    assert!(ui.input("mail-unread", Input::Activate));
    ui.poll_local(|| {});
    assert!(!ui.input("mail-previous", Input::Activate));
    assert!(ui.input("mail-next", Input::Activate));
    assert_eq!(
        ui.model().dock.inbox.browse.request,
        Some(InboxRequest::Browse {
            host: "host".into(),
            mailbox: "b".into(),
            query: "Zoë".into(),
            filter: InboxFilter::Unread,
            page: 1,
        })
    );
    ui.poll_local(|| {});
    assert_eq!(items(&ui, THREADS).len(), 1);
    assert!(!ui.input("mail-next", Input::Activate));
    ui.dispatch(change(Change::Open(old)));
    assert!(ui.node(BACK).is_none());
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui.input(BACK, Input::Activate));
    assert_eq!(
        ui.node("mail-count").unwrap().control.name(),
        "101 to 101 of 101"
    );
    assert!(ui.input("mail-previous", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(items(&ui, THREADS).len(), 100);
    assert!(ui.input(QUERY, Input::Edit("none".into())));
    assert!(ui.input(QUERY, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui
        .node("mail-empty")
        .unwrap()
        .control
        .name()
        .contains("No matching"));
    assert!(ui.input(QUERY, Input::Edit(String::new())));
    assert!(ui.input("mail-snoozed", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("mail-empty").unwrap().control.name(),
        InboxFilter::Snoozed.empty_message()
    );
}

#[test]
fn connected_inbox_retries_the_failed_read_and_discards_cancelled_details() {
    let first = Cell::new(true);
    let mut ui = desktop(move |request| {
        if matches!(request, InboxRequest::Thread { .. }) && first.replace(false) {
            return InboxData {
                error: Some("Mail access denied".into()),
                ..Default::default()
            };
        }
        answer(request)
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("mail-error").unwrap().control.name(),
        "Mail access denied"
    );
    assert!(ui.input("mail-retry", Input::Activate));
    ui.poll_local(|| {});
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui.input(BACK, Input::Activate));
    assert!(ui.input(THREADS, Input::Activate));
    assert!(ui.input(BACK, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-body").is_none());
    assert!(ui.node(THREADS).is_some());
}

#[test]
fn connected_inbox_rejects_foreign_pages_and_foreign_threads_and_handles_removed_accounts() {
    let step = Cell::new(0);
    let mut ui = desktop(move |request| {
        let mut response = answer(request);
        match step.get() {
            1 => Arc::make_mut(response.page.as_mut().unwrap()).host_id = "foreign".into(),
            3 => {
                Arc::make_mut(response.thread.as_mut().unwrap())
                    .connected_mail
                    .mailbox_id = "other".into()
            }
            4 => response = accounts("new-host", &[]),
            _ => {}
        }
        step.set(step.get() + 1);
        response
    });
    launch(&mut ui);
    assert!(ui.node("mail-error").is_some() && ui.node(THREADS).is_none());
    assert!(ui.input("mail-retry", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-error").is_some() && ui.node("mail-body").is_none());
    assert!(ui.input(REFRESH, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-empty").is_some());
    assert!(ui.node(THREADS).is_none() && ui.node(BACK).is_none());
    assert!(ui.node("mail-settings").is_some());
}

#[test]
fn connected_inbox_refresh_reselects_by_external_thread_and_message_id_only_on_the_same_host() {
    let refresh = Cell::new(0);
    let mut ui = desktop(move |request| {
        let mut data = answer(request);
        if data.mailboxes.is_some() {
            refresh.set(refresh.get() + 1);
            if refresh.get() == 3 {
                return accounts("other-host", &["a", "b"]);
            }
        }
        if refresh.get() == 2 {
            if let Some(page) = &mut data.page {
                Arc::make_mut(page).rows.swap(0, 3);
            }
        }
        if let Some(thread) = &mut data.thread {
            let messages = &mut Arc::make_mut(thread).conversation.messages;
            messages[0].id = "older".into();
            messages[1].id = "newest".into();
            if refresh.get() == 2 {
                messages.insert(0, InboxMessage::incoming("Zoë", "Even earlier", 1));
            }
        }
        data
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-older", Input::Activate));
    assert!(ui.input(REFRESH, Input::Activate));
    for _ in 0..3 {
        ui.poll_local(|| {});
    }
    assert!(
        ui.node("mail-body").is_some(),
        "Refresh lost the open conversation"
    );
    assert!(body(&ui).text().ends_with(OLDER));
    assert!(ui.input(BACK, Input::Cancel));
    assert_eq!(
        ui.node(THREADS).unwrap().selected,
        Some(items(&ui, THREADS)[3].id)
    );
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input(REFRESH, Input::Activate));
    for _ in 0..3 {
        ui.poll_local(|| {});
    }
    assert!(ui.node("mail-body").is_none());
    assert!(ui.node(THREADS).is_some());
}

#[test]
fn connected_inbox_offers_sync_for_saved_and_new_accounts_without_starting_it_on_open() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(
        ui.node("mail-sync").is_some(),
        "Saved Inbox lacks explicit sync"
    );
    assert!(ui.node("mail-sync-outlook").is_some());
    assert!(ui.node("mail-restart").is_some());
    assert!(ui.node("mail-stop").is_none());
    let mut empty = desktop(|request| {
        assert_eq!(request, InboxRequest::Mailboxes);
        accounts("host", &[])
    });
    launch(&mut empty);
    assert!(empty.node("mail-empty").is_some());
    assert!(empty.node("mail-sync").is_some());
    assert!(empty.node("mail-sync-outlook").is_some());
    assert!(empty.node("mail-restart").is_none());
}

#[test]
fn connected_inbox_refresh_keeps_an_opening_thread_after_it_moves_off_the_page() {
    let seen = Cell::new(false);
    let mut ui = desktop(move |request| {
        let mut data = answer(request);
        if let Some(page) = &mut data.page {
            if seen.replace(true) {
                Arc::make_mut(page).rows.remove(0);
            }
        }
        data
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    assert!(ui.input(REFRESH, Input::Activate));
    for _ in 0..3 {
        ui.poll_local(|| {});
    }
    assert!(
        ui.node("mail-body").is_some(),
        "Refresh lost a pending thread"
    );
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui.input(BACK, Input::Activate));
    assert_eq!(ui.take_focus(), Some(THREADS));
}

#[test]
fn connected_inbox_offers_composition_and_reply_without_sending_from_the_reader() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(ui.node("mail-new").is_some(), "Saved Inbox lacks New email");
    assert!(ui.node("mail-drafts").is_some());
    assert!(ui.node("mail-send").is_none());
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-reply").is_some());
    assert!(ui.node("mail-reply-all").is_some());
    assert!(ui.node("mail-send").is_none());
}

#[test]
fn connected_inbox_split_reader_keeps_keyboard_focus_and_browses_the_next_thread() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    let first = items(&ui, THREADS)[40].id;
    let next = items(&ui, THREADS)[41].id;
    assert!(ui.input(THREADS, Input::Open(first)));
    assert!(
        ui.node(THREADS).is_some(),
        "Opening wide mail removed the conversation list"
    );
    assert_eq!(ui.take_focus(), Some(THREADS));
    ui.poll_local(|| {});
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(first));
    assert!(ui.input(THREADS, Input::Down));
    assert!(ui.input(THREADS, Input::Activate));
    assert!(ui.node("mail-body").is_none());
    ui.poll_local(|| {});
    assert_eq!(
        ui.model().dock.inbox.browse.selected.as_deref(),
        Some("external-0-41")
    );
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(next));
    assert!(ui.input("mail-older", Input::Activate));
    for width in [1280., 1024., 1023., 390., 1100.] {
        ui.resize(width, 760.);
        assert!(body(&ui).text().ends_with(OLDER));
        if width >= 1024. {
            let left = ui.node(THREADS).unwrap().bounds;
            let right = ui.node("mail-body").unwrap().bounds;
            assert!(left.x + left.width <= right.x && right.width >= 300.);
            assert_eq!(left.width, 320.);
            assert_eq!(ui.node(THREADS).unwrap().selected, Some(next));
        } else {
            assert!(ui.node(THREADS).is_none());
        }
    }
    assert!(ui.input(BACK, Input::Activate));
    assert_eq!(ui.take_focus(), Some(THREADS));
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(next));
}

#[test]
fn connected_inbox_split_search_can_leave_a_reader_without_replacing_its_unsent_query() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(
        ui.input(QUERY, Input::Edit("none".into())),
        "The split reader removed the search field"
    );
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui.input("mail-search", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-body").is_none());
    assert!(ui.node("mail-empty").is_some());
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert!(ui.input(QUERY, Input::Edit(String::new())));
    assert!(ui.input("mail-search", Input::Activate));
    ui.poll_local(|| {});
    ui.resize(760., 700.);
    assert!(ui.input(THREADS, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BACK));
    assert!(ui.node(THREADS).is_none());
}

#[test]
fn connected_inbox_split_cards_reserve_the_preview_for_one_line_of_mail() {
    let mut ui = desktop(|request| {
        let mut result = answer(request);
        if let Some(page) = &mut result.page {
            let card = &mut Arc::make_mut(page).rows[0].card;
            card.sender = "Kai\nQuinn".into();
            card.subject = "Studio\r\nreview".into();
            card.preview = "First line\nNext line".into();
        }
        result
    });
    launch(&mut ui);
    let item = &items(&ui, THREADS)[0];
    assert!(
        item.footer.as_deref().unwrap().len() <= 13,
        "The list included a full timestamp beside the preview"
    );
    assert!(item.label.ends_with("Kai Quinn"));
    assert_eq!(item.detail.as_deref(), Some("Studio review"));
    assert_eq!(item.footer_lead.as_deref(), Some("First line Next line"));
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("mail-date").unwrap().control.accessibility_label(),
        Some(timestamp(3).as_str())
    );
}

#[test]
fn connected_inbox_layout_header_groups_account_switching_sync_and_folders() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert_eq!(
        ui.node("mail-title").unwrap().control.name(),
        "Email",
        "The connected account header did not identify Email"
    );
    let title = ui.node("mail-title").unwrap().bounds;
    let query = ui.node(QUERY).unwrap().bounds;
    for key in [
        "mail-settings",
        "mail-refresh",
        "mail-sync",
        "mail-sync-outlook",
    ] {
        let action = ui.node(key).unwrap().bounds;
        assert!(action.x > title.x && action.y < query.y);
    }
    let first = ui.node("mail-account-1").unwrap();
    assert!(first.control.name().contains("a@example.test"));
    let second = ui.node("mail-account-2").unwrap();
    assert!(second.control.name().contains("b@example.test"));
    assert!(first.bounds.y > title.y && first.bounds.y < query.y);
    assert!(first.bounds.x + first.bounds.width <= second.bounds.x);
    assert!(ui.node("mail-folder-unread").unwrap().bounds.x < title.x);
    assert!(ui.input("mail-account-2", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.model().dock.inbox.browse.mailbox().unwrap().provider,
        Outlook
    );
    assert!(ui.input("mail-folder-unread", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(ui.model().dock.inbox.browse.filter, InboxFilter::Unread);
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert!(ui.input("mail-next", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-previous", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-account-1", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.model().dock.inbox.browse.mailbox().unwrap().provider,
        Gmail
    );
}

#[test]
fn connected_inbox_layout_reader_keeps_copy_and_dates_above_the_document() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    let copy = ui.node("mail-copy").unwrap().bounds;
    let message = ui.node("mail-body").unwrap().bounds;
    assert!(
        copy.y + copy.height <= message.y,
        "Copy message text was below the saved document"
    );
    let date = ui.node("mail-date").unwrap().bounds;
    assert!(date.y < copy.y);
    assert!(ui.node("mail-older").unwrap().bounds.y < date.y);
    assert!(message.height > 100.);
    assert!(body(&ui).text().contains("Zoë <zoe@example.test>"));
    assert!(body(&ui).text().ends_with(NEWEST));
}

#[test]
fn connected_inbox_layout_keeps_the_sync_target_when_an_account_click_is_delayed() {
    let mut ui = desktop(|request| match request {
        InboxRequest::ResolveMail { .. } => InboxData::default(),
        _ => answer(request),
    });
    launch(&mut ui);
    let id = ui.model().dock.inbox.browse.accounts.items()[1].id;
    assert!(ui.input("mail-sync", Input::Activate));
    ui.dispatch(change(Change::Account(id)));
    assert_eq!(
        ui.model().dock.inbox.browse.mailbox().unwrap().provider,
        Gmail,
        "A delayed account click changed the mailbox during sync"
    );
    assert!(!ui.input("mail-account-2", Input::Activate));
}

#[test]
fn connected_inbox_layout_card_date_shares_only_the_sender_line() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    let rows = ui.model().dock.inbox.browse.rows.clone();
    assert_eq!(
        rows.cell_height(),
        Some(90),
        "Saved mail had no fixed density for its three lines"
    );
    struct Card(Rows);
    impl peel::App for Card {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let cell = Session::new(Card(rows), 320., 90.);
    let sender = cell.node("mail-card-sender").unwrap().bounds;
    let date = cell.node("mail-card-date").unwrap().bounds;
    let subject = cell.node("mail-card-subject").unwrap().bounds;
    let preview = cell.node("mail-card-preview").unwrap().bounds;
    assert_eq!(sender.y, date.y);
    assert!(sender.x + sender.width <= date.x && date.x + date.width <= 320.);
    assert!(subject.y >= date.y + date.height && preview.y >= subject.y + subject.height);
    assert!(preview.width > sender.width && preview.width >= 280.);
    assert!(preview.y + preview.height <= 90.);
}

#[test]
fn connected_inbox_layout_many_accounts_remain_navigable_at_every_width() {
    let mut ui = desktop(|request| match request {
        InboxRequest::Mailboxes => accounts("host", &["a", "b", "c", "d", "e"]),
        _ => answer(request),
    });
    launch(&mut ui);
    for width in [1280., 1024., 760., 390.] {
        ui.resize(width, 760.);
        assert_eq!(items(&ui, "mail-accounts").len(), 5);
        let accounts = ui.node("mail-accounts").unwrap().bounds;
        assert!(accounts.width >= 200. && accounts.height >= 64.);
        ui.set_focus(Some("mail-accounts"));
        for _ in 0..4 {
            assert!(ui.input("mail-accounts", Input::Down));
        }
        assert!(ui.input("mail-accounts", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(
            ui.model().dock.inbox.browse.mailbox().unwrap().mailbox_id,
            "e"
        );
        assert!(ui.input(THREADS, Input::Activate));
        ui.poll_local(|| {});
        let body = ui.node("mail-body").unwrap().bounds;
        assert!(
            body.width > 260. && body.height >= 95.,
            "reader {body:?} at {width}"
        );
        assert!(ui.input(BACK, Input::Activate));
        ui.set_focus(Some("mail-accounts"));
        for _ in 0..4 {
            assert!(ui.input("mail-accounts", Input::Up));
        }
        assert!(ui.input("mail-accounts", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(
            ui.model().dock.inbox.browse.mailbox().unwrap().mailbox_id,
            "a"
        );
    }
}
