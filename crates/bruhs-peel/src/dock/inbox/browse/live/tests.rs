use super::{
    super::tests::{accounts, answer, body, desktop, items, launch},
    *,
};
use bruhs_models::mail::MailboxRevision;
use peel::{Control, Input, Session};
use std::{cell::Cell, rc::Rc};

fn settle(ui: &mut Session<Sidebar>) {
    for _ in 0..6 {
        ui.poll_local(|| {});
    }
}

fn hint(mailbox: &str, revision: i64) -> mail::Update {
    mail::Update::Event(MailStreamEvent::MailboxChanged(MailboxRevision {
        mailbox_id: mailbox.into(),
        revision,
    }))
}

fn open() -> mail::Update {
    mail::Update::Event(MailStreamEvent::StreamOpened)
}

fn batch(ui: &mut Session<Sidebar>, events: Vec<mail::Update>) {
    ui.dispatch(action(Event::Batch(Some(events))));
}

fn revised(request: InboxRequest, rev: i64) -> InboxData {
    if matches!(request, InboxRequest::MailCounts) {
        let mut counts = accounts("host", &["b", "a"]);
        let saved = Arc::make_mut(counts.mailboxes.as_mut().unwrap());
        saved.mailboxes[1].threads = 44;
        saved.mailboxes[1].revision = rev;
        return counts;
    }
    let mut result = answer(request);
    if let Some(page) = &mut result.page {
        let page = Arc::make_mut(page);
        page.revision = rev;
        page.rows[0].card.sender = format!("Revision {rev}");
        if rev == 1 {
            page.rows.reverse();
        }
    }
    if let Some(thread) = &mut result.thread {
        let thread = Arc::make_mut(thread);
        for (i, message) in thread.conversation.messages.iter_mut().enumerate() {
            message.id = format!("saved-{i}");
            thread.connected_mail.messages[i].id.clone_from(&message.id);
        }
        if rev == 1 {
            thread.conversation.messages.reverse();
            thread.conversation.messages[1].body = "Saved after reconnect".into();
        }
    }
    result
}

#[test]
fn connected_inbox_reconnect_keeps_the_open_reply_and_reads_again_after_a_revision_reset() {
    let revision = Rc::new(Cell::new(12));
    let saved = Rc::new(Cell::new(0));
    let count = saved.clone();
    let rev = revision.clone();
    let mut ui = desktop(move |request| {
        if let InboxRequest::Compose(request) = request {
            let mail::Operation::Save {
                client,
                reply,
                content,
                ..
            } = request.operation
            else {
                panic!("No approvals")
            };
            assert_eq!(reply.as_ref().unwrap().message_id, "saved-0");
            count.set(count.get() + 1);
            return InboxData {
                compose: Some(Box::new(mail::Result {
                    draft: Some(mail::Draft {
                        client,
                        local: Some(1),
                        revision: 1,
                        reply,
                        content,
                        dirty: false,
                        pending: false,
                        consumed: false,
                        latest: None,
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            };
        }
        revised(request, rev.get())
    });
    launch(&mut ui);
    let id = items(&ui, THREADS)[0].id;
    let account = ui.model().dock.inbox.browse.accounts.items()[0].id;
    assert!(ui.input(THREADS, Input::Open(id)));
    settle(&mut ui);
    assert!(ui.input("mail-older", Input::Activate));
    assert!(ui.input("mail-reply", Input::Activate));
    assert_eq!(ui.take_focus(), Some("mail-write-body"));
    assert!(ui.input("mail-write-body", Input::Edit("Still typing 🍊".into())));
    revision.set(1);
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    let Control::Editor { value, .. } = &ui.node("mail-write-body").unwrap().control else {
        panic!("Missing reply")
    };
    assert_eq!(value, "Still typing 🍊");
    assert_eq!(ui.take_focus(), None);
    assert_eq!(saved.get(), 1);
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(body(&ui).text().ends_with("Saved after reconnect"));
    assert_eq!(
        ui.node("mail-position").unwrap().control.name(),
        "Message 2 of 2"
    );
    assert!(ui.input(BACK, Input::Activate));
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(id));
    assert_eq!(items(&ui, THREADS).last().unwrap().id, id);
    let first = &ui.model().dock.inbox.browse.accounts.items()[0];
    assert!(ui
        .node("mail-account-1")
        .unwrap()
        .control
        .name()
        .contains("44 threads"));
    assert_eq!(first.id, account);
    assert!(first.detail.as_deref().unwrap().contains("44 threads"));
    revision.set(2);
    batch(&mut ui, vec![hint("a", 2)]);
    settle(&mut ui);
    assert!(items(&ui, THREADS)[0].label.contains("Revision 2"));
}

#[test]
fn connected_inbox_live_batches_coalesce_and_leave_filtered_pages_in_place() {
    let reads = Rc::new(Cell::new(0));
    let calls = reads.clone();
    let mut ui = desktop(move |request| {
        if matches!(request, InboxRequest::Browse { .. }) {
            calls.set(calls.get() + 1);
        }
        revised(request, calls.get())
    });
    launch(&mut ui);
    assert!(ui.input(QUERY, Input::Edit("Zoë".into())));
    assert!(ui.input("mail-search", Input::Activate));
    settle(&mut ui);
    let first = items(&ui, THREADS)[0].id;
    batch(&mut ui, vec![hint("a", 2), hint("b", 9), hint("other", 12)]);
    settle(&mut ui);
    assert_eq!(reads.get(), 2);
    batch(&mut ui, vec![hint("a", 3), hint("a", 3)]);
    batch(&mut ui, vec![open(), open()]);
    settle(&mut ui);
    assert_eq!(reads.get(), 4);
    assert_eq!(items(&ui, THREADS)[0].id, first);
    assert!(ui.input("mail-show-new", Input::Activate));
    settle(&mut ui);
    assert!(ui.node("mail-show-new").is_none());
    assert!(items(&ui, THREADS)[0].label.contains("Revision 5"));
    let Control::Field { value, .. } = &ui.node(QUERY).unwrap().control else {
        panic!("Missing search")
    };
    assert_eq!(value, "");
}

#[test]
fn connected_inbox_rejects_delayed_live_results_after_switching_accounts() {
    let mut ui = desktop(|request| revised(request, 1));
    launch(&mut ui);
    batch(&mut ui, vec![hint("a", 3)]);
    let stale = ui.model().dock.inbox.browse.live.active.unwrap();
    assert!(ui.input("mail-account-2", Input::Activate));
    settle(&mut ui);
    let data = revised(
        InboxRequest::Browse {
            host: "host".into(),
            mailbox: "a".into(),
            query: String::new(),
            filter: InboxFilter::default(),
            page: 0,
        },
        42,
    );
    ui.dispatch(action(Event::Read(stale, Arc::new(data), None)));
    assert_eq!(
        ui.model().dock.inbox.browse.mailbox().unwrap().mailbox_id,
        "b"
    );
    assert!(items(&ui, THREADS)
        .last()
        .unwrap()
        .label
        .contains("Revision 1"));
}

#[test]
fn connected_inbox_live_warnings_follow_the_stream_and_refresh() {
    let mut ui = desktop(|request| revised(request, 1));
    launch(&mut ui);
    batch(&mut ui, vec![mail::Update::Disconnected; 2]);
    assert!(ui.node("mail-live-warning").is_none());
    batch(&mut ui, vec![mail::Update::Disconnected]);
    assert!(ui.node("mail-live-warning").is_some());
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    assert!(ui.node("mail-live-warning").is_none());
    batch(&mut ui, vec![mail::Update::Unreadable, open()]);
    settle(&mut ui);
    assert!(ui.node("mail-live-warning").is_some());
    assert!(ui.input(REFRESH, Input::Activate));
    settle(&mut ui);
    assert!(ui.node("mail-live-warning").is_none());
}

#[test]
fn connected_inbox_removed_thread_keeps_the_saved_reader_without_a_reply_target() {
    let missing = Rc::new(Cell::new(false));
    let removed = missing.clone();
    let mut ui = desktop(move |request| {
        if removed.get() && matches!(request, InboxRequest::Thread { .. }) {
            return InboxData {
                removed_thread: true,
                ..Default::default()
            };
        }
        revised(request, 1)
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    let text = body(&ui).text();
    missing.set(true);
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    assert_eq!(body(&ui).text(), text);
    assert!(ui.node("mail-removed").is_some());
    assert!(ui.node("mail-reply").is_none());
    missing.set(false);
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    assert!(ui.node("mail-removed").is_none());
    assert!(ui.node("mail-reply").is_some());
}

#[test]
fn connected_inbox_stream_follows_the_saved_mail_view_and_refresh_reuses_it() {
    let lease = Rc::new(());
    let track = Rc::downgrade(&lease);
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(
        InboxService::new(|request| std::future::ready(answer(request))).with_mail_events(
            move || {
                let owned = track.upgrade().unwrap();
                move || {
                    let _ = &owned;
                    std::future::pending()
                }
            },
        ),
    );
    let mut ui = Session::new(model, 1280., 760.);
    assert_eq!(Rc::strong_count(&lease), 1);
    launch(&mut ui);
    assert_eq!(Rc::strong_count(&lease), 2);
    assert!(ui.input(REFRESH, Input::Activate));
    settle(&mut ui);
    assert_eq!(Rc::strong_count(&lease), 2);
    assert!(ui.input("mail-chat", Input::Activate));
    assert_eq!(Rc::strong_count(&lease), 1);
}

#[test]
fn connected_inbox_lost_reply_origin_falls_back_to_the_saved_reader() {
    let missing = Rc::new(Cell::new(false));
    let removed = missing.clone();
    let mut ui = desktop(move |request| {
        if removed.get() && matches!(request, InboxRequest::Thread { .. }) {
            return InboxData {
                removed_thread: true,
                ..Default::default()
            };
        }
        revised(request, 1)
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    assert_eq!(ui.take_focus(), Some("mail-write-body"));
    missing.set(true);
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.node("mail-removed").is_some());
    assert_eq!(ui.take_focus(), Some(BACK));
}

#[test]
fn connected_inbox_new_arrivals_preserve_the_selected_document() {
    let rev = Rc::new(Cell::new(2));
    let revision = rev.clone();
    let mut ui = desktop(move |request| revised(request, revision.get()));
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    let document = body(&ui).clone();
    rev.set(1);
    batch(&mut ui, vec![open()]);
    settle(&mut ui);
    assert_eq!(
        ui.node("mail-position").unwrap().control.name(),
        "Message 1 of 2"
    );
    assert!(body(&ui).same_document(&document));
}

#[test]
fn connected_inbox_split_anchors_merge_batches_and_ignore_stale_rows_and_search_results() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    let first = items(&ui, THREADS)[0].id;
    let id = items(&ui, THREADS)[12].id;
    assert!(ui.input(THREADS, Input::Open(id)));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), Some(THREADS));
    let before = ui.node(THREADS).unwrap().bounds;
    assert!(ui.input(THREADS, Input::RowsAbove(id, 2)));
    assert!(ui.input(THREADS, Input::RowsAbove(id, 3)));
    assert_eq!(ui.node("mail-new-above").unwrap().control.name(), "5 new");
    assert_eq!(ui.node(THREADS).unwrap().bounds, before);
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(id));
    assert!(ui.input("mail-new-above", Input::Activate));
    assert_eq!(ui.take_focus(), Some(THREADS));
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(first));
    assert!(body(&ui).text().ends_with(super::super::tests::NEWEST));
    assert!(ui.input(THREADS, Input::RowsAbove(id, 1)));
    assert!(ui.input(THREADS, Input::RowsAbove(id, 0)));
    assert!(ui.node("mail-new-above").is_none());
    assert!(ui.input(QUERY, Input::Edit("Zoë".into())));
    assert!(ui.input("mail-search", Input::Activate));
    settle(&mut ui);
    let current = items(&ui, THREADS)[0].id;
    assert!(!ui.input(THREADS, Input::RowsAbove(id, 2)));
    assert!(!ui.input(THREADS, Input::RowsAbove(current, 2)));
    assert!(ui.node("mail-new-above").is_none());
}

#[test]
fn connected_inbox_split_missing_keyboard_row_falls_back_to_its_position() {
    let rev = Rc::new(Cell::new(2));
    let revision = rev.clone();
    let mut ui = desktop(move |request| {
        let mut response = revised(request, revision.get());
        if let Some(page) = &mut response.page {
            if revision.get() == 3 {
                Arc::make_mut(page).rows.remove(12);
            } else if revision.get() == 4 {
                Arc::make_mut(page).rows.truncate(10);
            }
        }
        response
    });
    launch(&mut ui);
    ui.set_focus(Some(THREADS));
    let selected = items(&ui, THREADS)[12].id;
    let next = items(&ui, THREADS)[13].id;
    let last = items(&ui, THREADS)[9].id;
    assert!(ui.input(THREADS, Input::Select(selected)));
    rev.set(3);
    batch(&mut ui, vec![hint("a", 3)]);
    settle(&mut ui);
    assert_eq!(items(&ui, THREADS)[12].id, next);
    assert_eq!(
        ui.node(THREADS).unwrap().selected,
        Some(next),
        "A vanished keyboard row sent focus to the start of the inbox"
    );
    rev.set(4);
    batch(&mut ui, vec![hint("a", 4)]);
    settle(&mut ui);
    assert_eq!(ui.node(THREADS).unwrap().selected, Some(last));
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(body(&ui).text().ends_with(super::super::tests::NEWEST));
}

#[test]
fn connected_inbox_split_hiding_the_list_clears_the_new_marker() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    let id = items(&ui, THREADS)[12].id;
    assert!(ui.input(THREADS, Input::Open(id)));
    settle(&mut ui);
    assert!(ui.input(THREADS, Input::RowsAbove(id, 2)));
    assert!(ui.node("mail-new-above").is_some());
    ui.resize(760., 760.);
    assert!(ui.node(THREADS).is_none());
    ui.resize(1280., 760.);
    assert!(ui.node(THREADS).is_some());
    assert!(
        ui.node("mail-new-above").is_none(),
        "A hidden list restored a stale arrival count"
    );
}

#[test]
fn connected_inbox_split_alerts_leave_the_saved_reader_in_place() {
    for (width, removed) in [(1280., true), (1280., false), (390., true)] {
        let missing = Rc::new(Cell::new(false));
        let gone = missing.clone();
        let mut ui = desktop(move |request| {
            if gone.get() && matches!(request, InboxRequest::Thread { .. }) {
                return InboxData {
                    removed_thread: true,
                    ..Default::default()
                };
            }
            revised(request, 2)
        });
        launch(&mut ui);
        ui.resize(width, 760.);
        assert!(ui.input(THREADS, Input::Activate));
        settle(&mut ui);
        let before = ui.node("mail-body").unwrap().bounds;
        let list = ui.node(THREADS).map(|node| node.bounds);
        missing.set(removed);
        batch(
            &mut ui,
            vec![if removed {
                open()
            } else {
                mail::Update::Unreadable
            }],
        );
        settle(&mut ui);
        assert_eq!(
            ui.node("mail-body").unwrap().bounds.y,
            before.y,
            "A live notice moved the saved email while reading"
        );
        assert_eq!(ui.node(THREADS).map(|node| node.bounds), list);
        let notice = ui
            .node(if removed {
                "mail-removed"
            } else {
                "mail-live-warning"
            })
            .unwrap();
        assert!(notice.bounds.y + notice.bounds.height <= before.y);
        if removed {
            assert!(notice.control.name().contains("Gmail"));
        }
    }
}

#[test]
fn connected_inbox_layout_marker_floats_over_the_list_without_shrinking_search() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    let id = items(&ui, THREADS)[19].id;
    assert!(ui.input(THREADS, Input::Open(id)));
    settle(&mut ui);
    let search = ui.node(QUERY).unwrap().bounds;
    let list = ui.node(THREADS).unwrap().bounds;
    assert!(ui.input(THREADS, Input::RowsAbove(id, 2)));
    let marker = ui.node("mail-new-above").unwrap().bounds;
    assert!(
        marker.y >= list.y && marker.y < list.y + 20.,
        "The new mail button was outside the conversation list"
    );
    assert!((marker.x + marker.width / 2. - list.x - list.width / 2.).abs() <= 1.);
    assert_eq!(ui.node(QUERY).unwrap().bounds, search);
    assert_eq!(ui.node(THREADS).unwrap().bounds, list);
    assert!(ui.input("mail-new-above", Input::Activate));
    assert_eq!(ui.take_focus(), Some(THREADS));
}
