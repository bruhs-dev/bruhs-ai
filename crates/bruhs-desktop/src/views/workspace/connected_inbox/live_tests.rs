//! Live Inbox updates through the real event stream route of the loopback
//! fixture: the view reads `stream_opened` and `mailbox_changed` frames the
//! test writes, and refetches over real HTTP.
use super::{element_key, live::removed_notice, tests::Server, Action, ConnectedInbox};
use crate::{app_state::DesktopState, server_client::ServerClient};
use bruhs_models::{connections::ServiceProvider, mail::*, AppView, InboxFilter, InboxMessage};
use bruhs_ui::zoom::px;
use gpui::{size, Entity, Modifiers, TestAppContext, VisualTestContext};
use std::{cell::Cell, rc::Rc, sync::atomic::Ordering as AtomicOrdering};

/// A row like the fixture's thread-a, for thread `external`.
fn row(base: &MailThreadRow, external: &str) -> MailThreadRow {
    let mut row = base.clone();
    row.card.id = format!("card-{external}");
    row.card.subject = format!("Subject of {external}");
    row.external_id = external.into();
    row
}

/// mailbox-a's browse route serves these threads at `revision`.
fn serve(server: &Server, revision: i64, threads: &[&str]) {
    let mut page = server.live.rows.lock().unwrap();
    let base = page.rows[0].clone();
    page.revision = revision;
    page.rows = threads.iter().map(|id| row(&base, id)).collect();
    page.total_matches = u64::try_from(threads.len()).unwrap();
}

fn changed(revision: i64) -> MailStreamEvent {
    changed_in("mailbox-a", revision)
}

fn changed_in(mailbox: &str, revision: i64) -> MailStreamEvent {
    MailStreamEvent::MailboxChanged(MailboxRevision {
        mailbox_id: mailbox.into(),
        revision,
    })
}

fn row_selector(external: &str) -> &'static str {
    Box::leak(format!("desktop-mail-row-{}", element_key(external)).into_boxed_str())
}

/// The Email view on the fixture's mailbox-a, its first page (thread-a and
/// thread-b at revision 1) loaded and its event stream open.
async fn live_inbox(
    cx: &mut TestAppContext,
) -> (Entity<ConnectedInbox>, Server, &mut VisualTestContext) {
    // HTTP and the stream use the real Tokio clock.
    cx.executor().allow_parking();
    let (workspace, cx) = super::super::performance_tests::fixture(cx);
    cx.simulate_resize(size(px(1600.0), px(1000.0)));
    let server = workspace.update(cx, |workspace, cx| {
        let server = Server::new(&cx.global::<DesktopState>().runtime);
        serve(&server, 1, &["thread-a", "thread-b"]);
        let client = ServerClient::new(&server.base, &server.base).unwrap();
        workspace.connected_inbox.update(cx, |view, cx| {
            view.set_test_client(client);
            view.refresh(cx);
            view.start_live_updates(cx);
        });
        workspace.active_view = AppView::Inbox;
        workspace.inbox_mail_visible = true;
        cx.notify();
        server
    });
    let mail = workspace.read_with(cx, |workspace, _| workspace.connected_inbox.clone());
    cx.condition(&mail, |view, _| {
        view.rows.is_some() && !view.test_loading() && view.live.opened
    })
    .await;
    cx.run_until_parked();
    (mail, server, cx)
}

async fn open_thread_a(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) {
    mail.update(cx, |view, cx| {
        view.action(Action::Thread("thread-a".into()), cx)
    });
    cx.condition(mail, |view, _| {
        view.thread.is_some() && !view.thread_loading
    })
    .await;
    cx.run_until_parked();
}

/// Waits until every frame written before it has been read: a hint for
/// another mailbox only marks the snapshot stale.
async fn drain(server: &Server, mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) {
    mail.update(cx, |view, _| view.live.snapshot_stale = false);
    server.live.push(&changed_in("mailbox-z", 1));
    cx.condition(mail, |view, _| view.live.snapshot_stale).await;
}

fn shown(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) -> (i64, Vec<String>) {
    mail.read_with(cx, |view, _| {
        let rows = view.rows.as_ref().unwrap();
        (
            rows.revision,
            rows.rows
                .iter()
                .map(|row| row.external_id.clone())
                .collect(),
        )
    })
}

#[gpui::test]
async fn a_change_hint_shows_the_new_thread_on_page_one(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    open_thread_a(&mail, cx).await;
    assert!(cx.debug_bounds(row_selector("thread-c")).is_none());
    let loading_seen = Rc::new(Cell::new(false));
    let seen = loading_seen.clone();
    let _watch = cx.update(|_, cx| {
        cx.observe(&mail, move |view, cx| {
            let view = view.read(cx);
            if view.test_loading() || view.thread_loading {
                seen.set(true);
            }
        })
    });

    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2) && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();

    assert!(
        cx.debug_bounds(row_selector("thread-c")).is_some(),
        "the new thread is rendered"
    );
    mail.read_with(cx, |view, _| {
        assert_eq!(view.selected_thread.as_deref(), Some("thread-a"));
        assert!(view.thread.is_some(), "the open thread stays open");
        assert!(!view.live.new_mail, "page 1 updates in place");
    });
    assert!(!loading_seen.get(), "no loading state is shown");
}

#[gpui::test]
async fn a_hint_on_page_two_or_during_search_shows_new_mail_and_keeps_rows(
    cx: &mut TestAppContext,
) {
    let (mail, server, cx) = live_inbox(cx).await;
    mail.update(cx, |view, cx| {
        view.action(Action::Filter(InboxFilter::Unread), cx)
    });
    cx.condition(&mail, |view, _| !view.test_loading()).await;

    // Page 2.
    server.live.rows.lock().unwrap().total_matches = 100;
    mail.update(cx, |view, cx| view.action(Action::Page(1), cx));
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.page == 1)
    })
    .await;
    let before = shown(&mail, cx);
    let browses = server.browse_count();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail).await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx), before, "page 2 keeps its rows");
    assert_eq!(server.browse_count(), browses, "page 2 reads no rows");
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_some());

    // A search.
    mail.update_in(cx, |view, window, cx| {
        view.query
            .update(cx, |input, cx| input.set_value("zoë", window, cx));
        view.action(Action::Search, cx);
    });
    cx.condition(&mail, |view, _| !view.test_loading()).await;
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("desktop-mail-new-mail").is_none(),
        "loading a page answers New mail"
    );
    let before = shown(&mail, cx);
    serve(
        &server,
        3,
        &["thread-d", "thread-c", "thread-a", "thread-b"],
    );
    server.live.push(&changed(3));
    cx.condition(&mail, |view, _| view.live.new_mail).await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx), before, "search results stay put");
    assert!(cx.debug_bounds(row_selector("thread-d")).is_none());

    let button = cx
        .debug_bounds("desktop-mail-new-mail")
        .expect("New mail is offered");
    cx.simulate_click(button.center(), Modifiers::default());
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.revision == 3)
    })
    .await;
    cx.run_until_parked();
    mail.read_with(cx, |view, cx| {
        assert_eq!(view.page, 0);
        assert_eq!(view.applied_query, "");
        assert_eq!(view.query.read(cx).value().as_str(), "");
        assert_eq!(view.filter, InboxFilter::Unread, "the filter stays");
        assert!(!view.live.new_mail);
    });
    assert!(cx.debug_bounds(row_selector("thread-d")).is_some());
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_none());
}

#[gpui::test]
async fn an_equal_or_older_revision_fetches_nothing(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    let requests = server.requests.lock().unwrap().len();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(1));
    server.live.push(&changed(0));
    drain(&server, &mail, cx).await;
    cx.run_until_parked();
    assert_eq!(
        server.requests.lock().unwrap().len(),
        requests,
        "no browse request, and none for another mailbox's hint"
    );
    assert_eq!(shown(&mail, cx).0, 1);
}

#[gpui::test]
async fn a_burst_of_hints_makes_at_most_two_fetches(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    let browses = server.browse_count();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    server.live.push(&changed(2));
    server.live.browse_held.notified().await;

    serve(
        &server,
        12,
        &["thread-e", "thread-c", "thread-a", "thread-b"],
    );
    for revision in 3..=12 {
        server.live.push(&changed(revision));
    }
    drain(&server, &mail, cx).await;
    mail.read_with(cx, |view, _| {
        assert!(view.live.in_flight && view.live.queued);
    });
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 12) && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert_eq!(server.browse_count() - browses, 2);
    assert!(cx.debug_bounds(row_selector("thread-e")).is_some());
}

#[gpui::test]
async fn an_older_response_never_overwrites_newer_rows(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;

    // A live read (revision 2) answers after a Refresh read (revision 3).
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    server.live.push(&changed(2));
    server.live.browse_held.notified().await;
    serve(
        &server,
        3,
        &["thread-d", "thread-c", "thread-a", "thread-b"],
    );
    mail.update(cx, |view, cx| view.refresh(cx));
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.revision == 3)
    })
    .await;
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| !view.live.in_flight).await;
    cx.run_until_parked();
    assert_eq!(
        shown(&mail, cx),
        (
            3,
            ["thread-d", "thread-c", "thread-a", "thread-b"]
                .map(String::from)
                .to_vec()
        )
    );

    // A hint during a Refresh read waits for it, then reads once more.
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    mail.update(cx, |view, cx| view.refresh(cx));
    server.live.browse_held.notified().await;
    serve(
        &server,
        4,
        &["thread-e", "thread-d", "thread-c", "thread-a", "thread-b"],
    );
    server.live.push(&changed(4));
    drain(&server, &mail, cx).await;
    mail.read_with(cx, |view, _| {
        assert!(view.live.queued && !view.live.in_flight)
    });
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.revision == 4)
    })
    .await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx).0, 4);
}

#[gpui::test]
async fn switching_mailbox_drops_a_late_live_result(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    server.live.push(&changed(2));
    server.live.browse_held.notified().await;

    mail.update(cx, |view, cx| {
        view.action(Action::Mailbox("mailbox-b".into()), cx)
    });
    cx.condition(&mail, |view, _| {
        !view.test_loading()
            && view
                .rows
                .as_ref()
                .is_some_and(|rows| rows.mailbox_id == "mailbox-b")
    })
    .await;
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| !view.live.in_flight).await;
    cx.run_until_parked();
    mail.read_with(cx, |view, _| {
        assert_eq!(view.mailbox.as_deref(), Some("mailbox-b"));
        let rows = view.rows.as_ref().unwrap();
        assert_eq!(rows.mailbox_id, "mailbox-b");
        assert!(rows.rows.is_empty(), "mailbox-a's late rows are dropped");
    });
    assert!(cx.debug_bounds(row_selector("thread-c")).is_none());
}

#[gpui::test]
async fn the_open_thread_gains_new_messages_without_touching_the_draft(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    open_thread_a(&mail, cx).await;
    mail.update_in(cx, |view, window, cx| {
        view.open_composer(false, Some(false), window, cx);
    });
    cx.run_until_parked();
    assert!(
        mail.read_with(cx, |view, _| view.compose_visible),
        "a reply is open"
    );
    let composer = mail.read_with(cx, |view, _| view.composer.clone());
    composer.update_in(cx, |composer, window, cx| {
        composer.test_body_field().focus(window, cx);
    });
    cx.simulate_input("Half-written reply");
    cx.run_until_parked();
    let draft = composer.read_with(cx, |composer, cx| composer.test_body_field().value(cx));
    assert!(draft.contains("Half-written reply"));
    let message = mail.read_with(cx, |view, _| view.message);

    let mut thread = server.live.thread.lock().unwrap().clone().unwrap();
    thread
        .conversation
        .receive(InboxMessage::incoming("Zoë", "A message sent just now", 4));
    let added = thread.conversation.messages.last().unwrap().id.clone();
    let mut detail = thread.connected_mail.messages.last().unwrap().clone();
    detail.id.clone_from(&added);
    detail.external_id = "message-2".into();
    thread.connected_mail.messages.push(detail);
    *server.live.thread.lock().unwrap() = Some(thread);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.thread
            .as_ref()
            .is_some_and(|thread| thread.conversation.messages.len() == 3)
    })
    .await;
    cx.run_until_parked();

    mail.read_with(cx, |view, _| {
        assert_eq!(view.message, message, "the message being read stays chosen");
        assert_eq!(view.composer.entity_id(), composer.entity_id());
        assert!(view.compose_visible, "the reply stays open");
        let thread = view.thread.as_ref().unwrap();
        assert_eq!(thread.conversation.messages[2].id, added);
    });
    assert_eq!(
        composer.read_with(cx, |composer, cx| composer.test_body_field().value(cx)),
        draft
    );

    // Back in the reader, the new message is the newer one.
    mail.update(cx, |view, cx| {
        view.compose_visible = false;
        cx.notify();
    });
    cx.run_until_parked();
    let newer = cx
        .debug_bounds("desktop-mail-newer-message")
        .expect("the reader is shown");
    cx.simulate_click(newer.center(), Modifiers::default());
    mail.read_with(cx, |view, _| assert_eq!(view.message, 2));
}

#[gpui::test]
async fn a_removed_open_thread_stays_open_with_a_notice(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    open_thread_a(&mail, cx).await;
    assert!(cx.debug_bounds("desktop-mail-thread-removed").is_none());
    let open = mail.read_with(cx, |view, _| view.thread.clone());

    *server.live.thread.lock().unwrap() = None;
    serve(&server, 2, &["thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.live.removed_notice.is_some() && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();

    assert!(cx.debug_bounds("desktop-mail-thread-removed").is_some());
    mail.read_with(cx, |view, _| {
        assert_eq!(view.live.removed_notice, Some(ServiceProvider::Gmail));
        assert_eq!(view.thread, open, "the old thread stays open");
        assert_eq!(view.selected_thread.as_deref(), Some("thread-a"));
        assert!(view.error.is_none(), "a removed thread is not an error");
    });
    assert_eq!(
        removed_notice(ServiceProvider::Gmail),
        "This conversation was removed from Gmail."
    );
    assert_eq!(
        removed_notice(ServiceProvider::Outlook),
        "This conversation was removed from Outlook."
    );

    // Back to the list clears it.
    mail.update(cx, |view, cx| view.action(Action::Back, cx));
    mail.read_with(cx, |view, _| assert!(view.live.removed_notice.is_none()));
}

#[gpui::test]
async fn a_later_stream_opened_reads_the_first_page_once(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    let browses = server.browse_count();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&MailStreamEvent::StreamOpened);
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2) && !view.live.in_flight
    })
    .await;
    drain(&server, &mail, cx).await;
    cx.run_until_parked();
    assert_eq!(server.browse_count() - browses, 1);
}

#[gpui::test]
async fn an_unreadable_frame_says_live_updates_are_unavailable(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server.live.push_raw(r#"{"kind":"from_a_newer_server"}"#);
    cx.condition(&mail, |view, _| view.notice.is_some()).await;
    mail.read_with(cx, |view, _| {
        assert_eq!(
            view.notice.as_deref(),
            Some("Live updates are unavailable; press Refresh to see new mail.")
        );
    });
}

/// A hint that arrives while a later page loads, when that load already
/// returns its revision, shows no "New mail".
#[gpui::test]
async fn a_hint_a_page_load_already_covers_shows_no_new_mail(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server.live.rows.lock().unwrap().total_matches = 100;
    mail.update(cx, |view, cx| view.action(Action::Page(1), cx));
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.page == 1)
    })
    .await;

    // Page 3 is read at revision 5; the hint for 5 arrives before it answers.
    serve(&server, 5, &["thread-c", "thread-a", "thread-b"]);
    server.live.rows.lock().unwrap().total_matches = 100;
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    mail.update(cx, |view, cx| view.action(Action::Page(2), cx));
    server.live.browse_held.notified().await;
    server.live.push(&changed(5));
    drain(&server, &mail, cx).await;
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.page == 2)
    })
    .await;
    cx.run_until_parked();
    mail.read_with(cx, |view, _| {
        assert_eq!(view.rows.as_ref().unwrap().revision, 5);
        assert!(!view.live.new_mail, "the shown rows already have it");
    });
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_none());
}

/// On page 1, a hint a Refresh read already covers reads nothing more.
#[gpui::test]
async fn a_hint_a_reload_already_covers_reads_nothing_more(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    serve(&server, 5, &["thread-c", "thread-a", "thread-b"]);
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    mail.update(cx, |view, cx| view.refresh(cx));
    server.live.browse_held.notified().await;
    server.live.push(&changed(5));
    drain(&server, &mail, cx).await;
    let browses = server.browse_count();
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.revision == 5)
    })
    .await;
    cx.run_until_parked();
    assert_eq!(server.browse_count(), browses, "no second read");
    mail.read_with(cx, |view, _| {
        assert!(!view.live.in_flight && !view.live.queued)
    });
}

/// A reconnect carries no revision, so one during a fetch still reads once
/// more after it.
#[gpui::test]
async fn a_reconnect_during_a_fetch_still_reads_once_more(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    let browses = server.browse_count();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.hold_browse.store(true, AtomicOrdering::Release);
    server.live.push(&changed(2));
    server.live.browse_held.notified().await;
    server.live.push(&MailStreamEvent::StreamOpened);
    drain(&server, &mail, cx).await;
    server.live.release_browse.notify_one();
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2)
            && !view.live.in_flight
            && !view.live.queued
    })
    .await;
    cx.run_until_parked();
    assert_eq!(server.browse_count() - browses, 2);
}

/// A hint while a thread opens is not lost when Back cancels the open.
#[gpui::test]
async fn a_hint_while_a_thread_opens_survives_back(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server.live.hold_thread.store(true, AtomicOrdering::Release);
    mail.update(cx, |view, cx| {
        view.action(Action::Thread("thread-a".into()), cx)
    });
    server.live.thread_held.notified().await;
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    drain(&server, &mail, cx).await;
    mail.update(cx, |view, cx| view.action(Action::Back, cx));
    server.live.release_thread.notify_one();
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2) && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds(row_selector("thread-c")).is_some());
}

/// In split view the list's "New email" and "Drafts" and the reader's
/// "Reply" and "Reply all" are drawn together; each answers its own click.
#[gpui::test]
async fn clicking_reply_in_split_view_opens_the_reply_composer(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox(cx).await;
    open_thread_a(&mail, cx).await;
    assert!(
        cx.debug_bounds("desktop-compose-entry-New email").is_some(),
        "split view shows the list's buttons too"
    );
    let reply = cx
        .debug_bounds("desktop-compose-entry-Reply")
        .expect("the reader offers Reply");
    cx.simulate_click(reply.center(), Modifiers::default());
    cx.run_until_parked();
    let (visible, composer, message) = mail.read_with(cx, |view, _| {
        let thread = view.thread.as_ref().unwrap();
        (
            view.compose_visible,
            view.composer.clone(),
            thread.conversation.messages[view.message].id.clone(),
        )
    });
    assert!(visible, "Reply opens the composer");
    let target = composer
        .read_with(cx, |composer, _| composer.test_reply_target())
        .expect("the draft replies to the open thread");
    assert_eq!(target.external_thread_id, "thread-a");
    assert_eq!(target.message_id, message);
}
