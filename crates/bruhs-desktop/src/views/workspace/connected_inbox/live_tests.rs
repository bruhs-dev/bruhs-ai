//! Live Inbox updates through the real event stream route of the loopback
//! fixture: the view reads `stream_opened` and `mailbox_changed` frames the
//! test writes, and refetches over real HTTP.
use super::{element_key, live::removed_notice, tests::Server, Action, ConnectedInbox};
use crate::{
    app_state::DesktopState,
    server_client::{ServerClient, SseMessage},
};
use bruhs_models::{connections::ServiceProvider, mail::*, AppView, InboxFilter, InboxMessage};
use bruhs_ui::zoom::px;
use gpui::{
    point, size, Entity, Modifiers, MouseButton, Pixels, ScrollDelta, ScrollEvent, ScrollHandle,
    TestAppContext, VisualTestContext,
};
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
    live_inbox_with(cx, (1600.0, 1000.0), &["thread-a", "thread-b"]).await
}

/// The same in a `width` by `height` window, its first page `threads`.
/// The stream's `stream_opened` reads the page once more, quietly.
async fn live_inbox_with<'a>(
    cx: &'a mut TestAppContext,
    window: (f32, f32),
    threads: &[&str],
) -> (Entity<ConnectedInbox>, Server, &'a mut VisualTestContext) {
    let (mail, server, cx) = loaded_inbox_with(cx, window, threads).await;
    mail.update(cx, |view, cx| view.start_live_updates(cx));
    server.live.stream_opened.notified().await;
    let requests = server.requests.clone();
    let browses = move || {
        requests
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.starts_with("GET /api/mail/mailboxes/mailbox-a/threads?"))
            .count()
    };
    cx.condition(&mail, move |view, _| {
        browses() == 2 && !view.live.in_flight && !view.live.queued
    })
    .await;
    counts_settled(&mail, cx);
    (mail, server, cx)
}

/// Waits for the account counts read the stream's opening began. A read
/// that changes no count draws nothing, so this polls.
fn counts_settled(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if mail.read_with(cx, |view, _| view.live.counts.idle()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the account counts were read");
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

/// Waits until every frame written before it has been read. A hint for
/// mailbox-b at a new revision reads the account counts again, and only a
/// read that began after it applies mailbox-b's: once its new count shows,
/// that frame and every one before it were read.
async fn drain(server: &Server, mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) {
    let revision = mail.read_with(cx, |view, _| {
        view.snapshot.as_ref().unwrap().mailboxes[1].revision + 1
    });
    let threads = revision.unsigned_abs() + 1000;
    server.live.set_counts("mailbox-b", revision, threads);
    server.live.push(&changed_in("mailbox-b", revision));
    cx.condition(mail, move |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == threads)
    })
    .await;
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
    assert_eq!(
        server.browse_count(),
        browses + 1,
        "page 2 is read once to compare"
    );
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
    // Not the account counts, which another mailbox's hint reads.
    let others = || {
        let all = server.requests.lock().unwrap().len();
        all - server.mailbox_reads()
    };
    let requests = others();
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(1));
    server.live.push(&changed(0));
    drain(&server, &mail, cx).await;
    cx.run_until_parked();
    assert_eq!(others(), requests, "no browse or thread request");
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
    cx.condition(&mail, |view, _| view.live_unavailable()).await;
    cx.run_until_parked();
    assert!(unavailable_drawn(cx), "the header says so");
}

/// The last frame drew the header's live notice.
fn unavailable_drawn(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("desktop-mail-live-unavailable").is_some()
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

/// Sixty threads, `thread-00` to `thread-59`.
fn sixty() -> Vec<String> {
    (0..60).map(|index| format!("thread-{index:02}")).collect()
}

fn names(threads: &[String]) -> Vec<&str> {
    threads.iter().map(String::as_str).collect()
}

/// `added`, then `threads`.
fn with_new(added: &[&str], threads: &[String]) -> Vec<String> {
    added
        .iter()
        .map(|id| (*id).to_owned())
        .chain(threads.iter().cloned())
        .collect()
}

const SPLIT: (f32, f32) = (1280.0, 800.0);
const SINGLE: (f32, f32) = (800.0, 800.0);

/// The pane whose scroll the rows move with: the list column beside an
/// open thread, else the whole page.
#[derive(Clone, Copy)]
enum Pane {
    List,
    Page,
}

impl Pane {
    const fn selector(self) -> &'static str {
        match self {
            Self::List => "desktop-mail-list-scroll",
            Self::Page => "desktop-mail-scroll",
        }
    }

    fn handle(self, view: &ConnectedInbox) -> ScrollHandle {
        match self {
            Self::List => view.list_scroll.clone(),
            Self::Page => view.page_scroll.clone(),
        }
    }
}

fn offset_of(
    mail: &Entity<ConnectedInbox>,
    cx: &mut VisualTestContext,
    handle: impl Fn(&ConnectedInbox) -> ScrollHandle,
) -> Pixels {
    mail.read_with(cx, |view, _| handle(view).offset().y)
}

/// A mouse wheel turn of `dy` over `selector`.
fn wheel(cx: &mut VisualTestContext, selector: &'static str, dy: f32) {
    let over = cx.debug_bounds(selector).expect("the pane is drawn");
    cx.simulate_event(ScrollEvent {
        position: over.center(),
        delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

/// Scrolls `pane` so `external`'s row is the first one in view.
fn scroll_row_to_top(
    mail: &Entity<ConnectedInbox>,
    cx: &mut VisualTestContext,
    pane: Pane,
    external: &str,
) {
    let view = cx.debug_bounds(pane.selector()).expect("the pane is drawn");
    let row = cx
        .debug_bounds(row_selector(external))
        .expect("the row is drawn");
    mail.update(cx, |inbox, cx| {
        let handle = pane.handle(inbox);
        let offset = handle.offset();
        handle.set_offset(point(offset.x, offset.y - (row.top() - view.top())));
        cx.notify();
    });
    cx.run_until_parked();
    let row = cx.debug_bounds(row_selector(external)).unwrap();
    assert!(
        (row.top() - view.top()).abs() < px(1.0),
        "{external} is first"
    );
}

/// thread-a's newest message, the one the reader opens on, is long enough
/// to scroll.
fn long_message(server: &Server) {
    let body = (1..=120).map(|line| format!("Line {line}\n")).collect();
    server
        .live
        .thread
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .conversation
        .messages
        .last_mut()
        .unwrap()
        .body = body;
}

/// thread-a gains a third message.
fn append_message(server: &Server) {
    let mut thread = server.live.thread.lock().unwrap().clone().unwrap();
    thread
        .conversation
        .receive(InboxMessage::incoming("Zoë", "A message sent just now", 4));
    let added = thread.conversation.messages.last().unwrap().id.clone();
    let mut detail = thread.connected_mail.messages.last().unwrap().clone();
    detail.id = added;
    detail.external_id = "message-2".into();
    thread.connected_mail.messages.push(detail);
    *server.live.thread.lock().unwrap() = Some(thread);
}

/// Serves `threads` at `revision`, announces it and waits for the view to
/// apply it.
async fn hint(
    server: &Server,
    mail: &Entity<ConnectedInbox>,
    cx: &mut VisualTestContext,
    revision: i64,
    threads: &[String],
) {
    serve(server, revision, &names(threads));
    server.live.push(&changed(revision));
    cx.condition(mail, move |view, _| {
        view.rows
            .as_ref()
            .is_some_and(|rows| rows.revision == revision)
            && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
}

fn marker(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) -> Option<String> {
    let label = mail.read_with(cx, |view, _| view.new_marker_label());
    assert_eq!(
        label.is_some(),
        cx.debug_bounds("desktop-mail-new-marker").is_some(),
        "the marker is drawn exactly when it has a label"
    );
    label.map(|label| label.to_string())
}

/// Sixty threads scrolled so thread-20 is first in `pane`, then a hint
/// adds three above it. Returns thread-20's top before and after.
async fn three_new_above(
    cx: &mut TestAppContext,
    pane: Pane,
) -> (
    Entity<ConnectedInbox>,
    Server,
    &mut VisualTestContext,
    (Pixels, Pixels),
) {
    let threads = sixty();
    let window = match pane {
        Pane::List => SPLIT,
        Pane::Page => SINGLE,
    };
    let (mail, server, cx) = live_inbox_with(cx, window, &names(&threads)).await;
    if matches!(pane, Pane::List) {
        open_thread_a(&mail, cx).await;
    }
    scroll_row_to_top(&mail, cx, pane, "thread-20");
    let before = cx.debug_bounds(row_selector("thread-20")).unwrap().top();
    assert_eq!(marker(&mail, cx), None);
    let next = with_new(&["new-0", "new-1", "new-2"], &threads);
    hint(&server, &mail, cx, 2, &next).await;
    let after = cx.debug_bounds(row_selector("thread-20")).unwrap().top();
    (mail, server, cx, (before, after))
}

#[gpui::test]
async fn split_view_list_and_reader_scroll_independently(cx: &mut TestAppContext) {
    let threads = sixty();
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    long_message(&server);
    open_thread_a(&mail, cx).await;
    let search = cx.debug_bounds("desktop-mail-search").unwrap();
    let list = |view: &ConnectedInbox| view.list_scroll.clone();
    let reader = |view: &ConnectedInbox| view.reader_scroll.clone();

    wheel(cx, "desktop-mail-list-scroll", -300.0);
    assert_eq!(offset_of(&mail, cx, list), px(-300.0));
    assert_eq!(offset_of(&mail, cx, reader), px(0.0), "the reader stays");

    wheel(cx, "desktop-mail-reader-scroll", -200.0);
    assert_eq!(offset_of(&mail, cx, reader), px(-200.0));
    assert_eq!(offset_of(&mail, cx, list), px(-300.0), "the list stays");

    assert_eq!(
        cx.debug_bounds("desktop-mail-search").unwrap(),
        search,
        "the browse controls stay above both"
    );
    let (list, reader) = (
        cx.debug_bounds("desktop-mail-list-scroll").unwrap(),
        cx.debug_bounds("desktop-mail-reader-scroll").unwrap(),
    );
    assert!(list.top() >= search.bottom() && reader.top() >= search.bottom());
    assert_eq!(list.bottom(), reader.bottom(), "both fill the height");
    assert!((list.size.width - px(320.0)).abs() < px(1.0));
}

#[gpui::test]
async fn new_threads_above_keep_the_visible_row_in_place(cx: &mut TestAppContext) {
    let (mail, _server, cx, (before, after)) = three_new_above(cx, Pane::List).await;
    assert!(
        (after - before).abs() <= px(1.0),
        "thread-20 moved from {before:?} to {after:?}"
    );
    assert_eq!(marker(&mail, cx).as_deref(), Some("3 new"));
    assert_eq!(
        offset_of(&mail, cx, |view| view.reader_scroll.clone()),
        px(0.0)
    );
}

#[gpui::test]
async fn the_same_holds_in_single_view(cx: &mut TestAppContext) {
    let (mail, _server, cx, (before, after)) = three_new_above(cx, Pane::Page).await;
    assert!(
        cx.debug_bounds("desktop-mail-list-scroll").is_none(),
        "one scroll at this width"
    );
    assert!(
        (after - before).abs() <= px(1.0),
        "thread-20 moved from {before:?} to {after:?}"
    );
    assert_eq!(marker(&mail, cx).as_deref(), Some("3 new"));
}

#[gpui::test]
async fn at_the_top_new_threads_simply_appear(cx: &mut TestAppContext) {
    let threads = sixty();
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    open_thread_a(&mail, cx).await;
    hint(&server, &mail, cx, 2, &with_new(&["new-0"], &threads)).await;
    assert_eq!(
        offset_of(&mail, cx, |view| view.list_scroll.clone()),
        px(0.0)
    );
    let list = cx.debug_bounds("desktop-mail-list-scroll").unwrap();
    let new = cx.debug_bounds(row_selector("new-0")).unwrap();
    assert!(new.top() >= list.top(), "the new thread is in view");
    assert!(new.top() < cx.debug_bounds(row_selector("thread-00")).unwrap().top());
    assert_eq!(marker(&mail, cx), None);
}

#[gpui::test]
async fn clicking_the_marker_scrolls_to_the_top_and_clears_it(cx: &mut TestAppContext) {
    let (mail, _server, cx, _) = three_new_above(cx, Pane::List).await;
    let button = cx
        .debug_bounds("desktop-mail-new-marker")
        .expect("the marker is shown");
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        offset_of(&mail, cx, |view| view.list_scroll.clone()),
        px(0.0)
    );
    assert_eq!(marker(&mail, cx), None);
    let list = cx.debug_bounds("desktop-mail-list-scroll").unwrap();
    assert!(cx.debug_bounds(row_selector("new-0")).unwrap().top() >= list.top());
}

#[gpui::test]
async fn scrolling_to_the_top_clears_the_marker(cx: &mut TestAppContext) {
    let (mail, _server, cx, _) = three_new_above(cx, Pane::List).await;
    wheel(cx, "desktop-mail-list-scroll", 200.0);
    assert_eq!(
        marker(&mail, cx).as_deref(),
        Some("3 new"),
        "still below the new threads"
    );
    wheel(cx, "desktop-mail-list-scroll", 100_000.0);
    assert_eq!(
        offset_of(&mail, cx, |view| view.list_scroll.clone()),
        px(0.0)
    );
    assert_eq!(marker(&mail, cx), None);
}

#[gpui::test]
async fn identical_rows_change_nothing(cx: &mut TestAppContext) {
    let threads = sixty();
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    open_thread_a(&mail, cx).await;
    scroll_row_to_top(&mail, cx, Pane::List, "thread-20");
    let list = |view: &ConnectedInbox| view.list_scroll.clone();
    let offset = offset_of(&mail, cx, list);
    let bounds = |cx: &mut VisualTestContext| {
        threads
            .iter()
            .map(|id| cx.debug_bounds(row_selector(id)).unwrap())
            .collect::<Vec<_>>()
    };
    let rows = bounds(cx);

    hint(&server, &mail, cx, 2, &threads).await;
    assert_eq!(offset_of(&mail, cx, list), offset);
    assert_eq!(bounds(cx), rows);
    assert_eq!(marker(&mail, cx), None);

    // The same rows at a newer revision only record the revision.
    let notified = Rc::new(Cell::new(0));
    let count = notified.clone();
    let _watch = cx.update(|_, cx| cx.observe(&mail, move |_, _| count.set(count.get() + 1)));
    let mut page = mail.read_with(cx, |view, _| view.rows.clone().unwrap());
    page.revision = 3;
    mail.update(cx, |view, cx| view.apply_live_rows(page, false, cx));
    cx.run_until_parked();
    assert_eq!(notified.get(), 0, "nothing to draw");
    assert_eq!(shown(&mail, cx).0, 3);
    assert_eq!(offset_of(&mail, cx, list), offset);
}

#[gpui::test]
async fn the_reader_offset_survives_an_appended_message(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&sixty())).await;
    long_message(&server);
    open_thread_a(&mail, cx).await;
    let reader = |view: &ConnectedInbox| view.reader_scroll.clone();
    wheel(cx, "desktop-mail-reader-scroll", -200.0);
    assert_eq!(offset_of(&mail, cx, reader), px(-200.0));

    append_message(&server);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.thread
            .as_ref()
            .is_some_and(|thread| thread.conversation.messages.len() == 3)
            && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert_eq!(offset_of(&mail, cx, reader), px(-200.0));
}

/// Rows the person loads (another filter here) are not the ones the marker
/// counted against.
#[gpui::test]
async fn loading_other_rows_clears_the_marker(cx: &mut TestAppContext) {
    let (mail, _server, cx, _) = three_new_above(cx, Pane::Page).await;
    assert_eq!(marker(&mail, cx).as_deref(), Some("3 new"));
    mail.update(cx, |view, cx| {
        view.action(Action::Filter(InboxFilter::Unread), cx)
    });
    cx.condition(&mail, |view, _| !view.test_loading()).await;
    cx.run_until_parked();
    assert_eq!(marker(&mail, cx), None);
}

/// A key press as the app gets it: gpui clicks a focused button on key up.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).expect("keystroke");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// Sixty threads with thread-a, the one the fixture can open, at `at`.
fn sixty_with_a(at: usize) -> Vec<String> {
    let mut threads = sixty();
    threads[at] = "thread-a".into();
    threads
}

fn top_of(cx: &mut VisualTestContext, external: &str) -> Pixels {
    cx.debug_bounds(row_selector(external)).unwrap().top()
}

fn assert_near(actual: Pixels, wanted: Pixels, what: &str) {
    assert!(
        (actual - wanted).abs() <= px(1.0),
        "{what}: {actual:?}, wanted {wanted:?}"
    );
}

/// The shown page with `added` in front, at `revision`.
fn page_with(
    mail: &Entity<ConnectedInbox>,
    cx: &mut VisualTestContext,
    revision: i64,
    added: &[&str],
) -> MailThreadsPage {
    let mut page = mail.read_with(cx, |view, _| view.rows.clone().unwrap());
    let base = page.rows[0].clone();
    page.revision = revision;
    page.rows = added
        .iter()
        .map(|id| row(&base, id))
        .chain(page.rows)
        .collect();
    page.total_matches = u64::try_from(page.rows.len()).unwrap();
    page
}

/// Two updates applied before any frame draws (the view hidden, say) move
/// the list by both, not by the first twice.
#[gpui::test]
async fn updates_applied_between_frames_add_up(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox_with(cx, SPLIT, &names(&sixty())).await;
    open_thread_a(&mail, cx).await;
    scroll_row_to_top(&mail, cx, Pane::List, "thread-20");
    let before = top_of(cx, "thread-20");
    let height = cx
        .debug_bounds(row_selector("thread-20"))
        .unwrap()
        .size
        .height;
    let list = |view: &ConnectedInbox| view.list_scroll.clone();
    let offset = offset_of(&mail, cx, list);

    let first = page_with(&mail, cx, 2, &["new-0"]);
    let mut second = first.clone();
    second.revision = 3;
    second.rows.insert(0, row(&first.rows[0], "new-1"));
    // Read inside the update: leaving it flushes effects, which draws.
    let unframed = mail.update(cx, |view, cx| {
        view.apply_live_rows(first, false, cx);
        view.apply_live_rows(second, false, cx);
        view.list_scroll.offset().y
    });
    assert_near(unframed, offset - height * 2.0, "the offset before a frame");
    cx.run_until_parked();
    assert_near(top_of(cx, "thread-20"), before, "thread-20");
    assert_eq!(marker(&mail, cx).as_deref(), Some("2 new"));
}

/// A line break in a subject or sender keeps the row one line high.
#[gpui::test]
async fn a_line_break_in_a_subject_or_sender_stays_on_one_line(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &["thread-a", "thread-b"]).await;
    let page = {
        let mut page = server.live.rows.lock().unwrap();
        page.revision = 2;
        page.rows[0].card.subject = "First line\nSecond line\r\nThird".into();
        page.rows[0].card.sender = "Zoë\nZ".into();
        page.clone()
    };
    mail.update(cx, |view, cx| view.apply_live_rows(page, false, cx));
    cx.run_until_parked();
    let (a, b) = (
        cx.debug_bounds(row_selector("thread-a")).unwrap(),
        cx.debug_bounds(row_selector("thread-b")).unwrap(),
    );
    assert_eq!(a.size.height, b.size.height);
}

/// New rows above whose subject would wrap onto two lines: the row in view
/// still holds.
#[gpui::test]
async fn new_rows_with_two_line_subjects_keep_the_visible_row_in_place(cx: &mut TestAppContext) {
    let threads = sixty();
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    open_thread_a(&mail, cx).await;
    scroll_row_to_top(&mail, cx, Pane::List, "thread-20");
    let before = top_of(cx, "thread-20");
    serve(&server, 2, &names(&with_new(&["new-0", "new-1"], &threads)));
    for row in &mut server.live.rows.lock().unwrap().rows[..2] {
        row.card.subject = "A subject\nthat breaks".into();
    }
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2) && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert_near(top_of(cx, "thread-20"), before, "thread-20");
    assert_eq!(marker(&mail, cx).as_deref(), Some("2 new"));
}

/// Enter on a row opens its thread in split view, which moves the rows
/// into their own column; focus stays on the row, so Tab goes on to the
/// next one.
#[gpui::test]
async fn opening_a_thread_by_keyboard_keeps_focus_on_its_row(cx: &mut TestAppContext) {
    let threads = sixty_with_a(5);
    let (mail, _server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    cx.update(|window, _| window.activate_window());
    let row_four = cx.debug_bounds(row_selector("thread-04")).unwrap();
    // The switch above the rows leaves row four's centre below the window,
    // so press its top.
    cx.simulate_mouse_down(
        row_four.origin + point(px(20.0), px(20.0)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.run_until_parked();
    press(cx, "tab");
    press(cx, "enter");
    cx.condition(&mail, |view, _| {
        view.thread.is_some() && !view.thread_loading
    })
    .await;
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("desktop-mail-list-scroll").is_some(),
        "split view"
    );
    press(cx, "tab");
    press(cx, "enter");
    mail.read_with(cx, |view, _| {
        assert_eq!(view.selected_thread.as_deref(), Some("thread-06"));
    });
}

/// Opening a thread from a scrolled list at 1280 px keeps the clicked row
/// where it was; Back keeps it too, after scrolling the list column.
#[gpui::test]
async fn opening_and_closing_a_thread_keeps_the_list_in_place(cx: &mut TestAppContext) {
    let threads = sixty_with_a(40);
    let (mail, _server, cx) = live_inbox_with(cx, SPLIT, &names(&threads)).await;
    scroll_row_to_top(&mail, cx, Pane::Page, "thread-36");
    let before = top_of(cx, "thread-a");
    let row = cx.debug_bounds(row_selector("thread-a")).unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    cx.condition(&mail, |view, _| {
        view.thread.is_some() && !view.thread_loading
    })
    .await;
    cx.run_until_parked();
    let list = cx.debug_bounds("desktop-mail-list-scroll").unwrap();
    let opened = cx.debug_bounds(row_selector("thread-a")).unwrap();
    assert!(
        opened.top() >= list.top() && opened.bottom() <= list.bottom(),
        "the clicked row is in view"
    );
    assert_near(opened.top(), before, "after opening");

    wheel(cx, "desktop-mail-list-scroll", -90.0);
    let scrolled = top_of(cx, "thread-a");
    let back = cx.debug_bounds("desktop-mail-back").unwrap();
    cx.simulate_click(back.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-mail-list-scroll").is_none());
    assert_near(top_of(cx, "thread-a"), scrolled, "after Back");
}

fn auto_check_on(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) -> Option<bool> {
    mail.read_with(cx, |view, _| {
        view.schedules
            .iter()
            .find(|row| row.mailbox_id == "mailbox-a")
            .map(|row| row.automatic)
    })
}

fn puts(server: &Server) -> Vec<bool> {
    server
        .live
        .schedule_puts
        .lock()
        .unwrap()
        .iter()
        .map(|body| body["automatic"].as_bool().unwrap())
        .collect()
}

#[gpui::test]
async fn the_switch_reflects_and_sets_the_account_setting(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    cx.run_until_parked();
    assert_eq!(auto_check_on(&mail, cx), Some(true));
    let switch = cx
        .debug_bounds("desktop-mail-auto-check")
        .expect("the switch shows");
    cx.simulate_click(switch.center(), Modifiers::default());
    cx.condition(&mail, |view, _| !view.schedule_saving).await;
    cx.run_until_parked();
    assert_eq!(puts(&server), [false]);
    assert_eq!(auto_check_on(&mail, cx), Some(false));
    assert!(mail.read_with(cx, |view, _| view.error.is_none()));
}

#[gpui::test]
async fn a_failed_put_reverts_the_switch(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server
        .live
        .fail_schedule_put
        .store(true, AtomicOrdering::Release);
    let switch = cx.debug_bounds("desktop-mail-auto-check").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    cx.condition(&mail, |view, _| !view.schedule_saving).await;
    cx.run_until_parked();
    assert_eq!(puts(&server), [false]);
    assert_eq!(auto_check_on(&mail, cx), Some(true), "the switch reverts");
    mail.read_with(cx, |view, _| {
        assert_eq!(
            view.error.as_deref(),
            Some(
                "The mail server could not complete this request. Retry; already saved mail was retained."
            )
        );
    });
}

#[gpui::test]
async fn the_switch_works_by_keyboard(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    cx.update(|window, _| window.activate_window());
    // Focus the last account chip, just before the switch, then Tab onto it.
    let chip = cx
        .debug_bounds(Box::leak(
            format!("mailbox-{}", element_key("mailbox-b")).into_boxed_str(),
        ))
        .expect("the account chip");
    cx.simulate_mouse_down(chip.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    press(cx, "tab");
    press(cx, "space");
    cx.condition(&mail, |view, _| !view.schedule_saving).await;
    assert_eq!(puts(&server), [false], "Space on the focused switch saves");
    assert_eq!(auto_check_on(&mail, cx), Some(false));
}

#[gpui::test]
async fn the_switch_is_hidden_without_a_schedule(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (workspace, cx) = super::super::performance_tests::fixture(cx);
    let server = workspace.update(cx, |workspace, cx| {
        let server = Server::new(&cx.global::<DesktopState>().runtime);
        *server.live.schedules.lock().unwrap() = None;
        serve(&server, 1, &["thread-a"]);
        let client = ServerClient::new(&server.base, &server.base).unwrap();
        workspace.connected_inbox.update(cx, |view, cx| {
            view.set_test_client(client);
            view.refresh(cx);
        });
        workspace.active_view = AppView::Inbox;
        workspace.inbox_mail_visible = true;
        cx.notify();
        server
    });
    let mail = workspace.read_with(cx, |workspace, _| workspace.connected_inbox.clone());
    cx.condition(&mail, |view, _| view.rows.is_some() && !view.test_loading())
        .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-mail-auto-check").is_none());
    mail.read_with(cx, |view, _| {
        assert!(view.error.is_none(), "the rest of the view loads");
        assert!(view.schedules.is_empty());
    });
    drop(server);
}

/// A second toggle while a save is out is ignored: one PUT, and the answer
/// of the first stays shown.
#[gpui::test]
async fn a_toggle_while_saving_is_ignored(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server
        .live
        .hold_schedule_put
        .store(true, AtomicOrdering::Release);
    let switch = cx.debug_bounds("desktop-mail-auto-check").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    server.live.put_held.notified().await;
    assert_eq!(auto_check_on(&mail, cx), Some(false), "it moves at once");
    cx.simulate_click(switch.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        auto_check_on(&mail, cx),
        Some(false),
        "the second press does nothing"
    );
    server.live.release_put.notify_one();
    cx.condition(&mail, |view, _| !view.schedule_saving).await;
    cx.run_until_parked();
    assert_eq!(puts(&server), [false], "one PUT");
    assert_eq!(auto_check_on(&mail, cx), Some(false));
}

/// A save that fails after a Refresh dropped the account's schedule still
/// says so.
#[gpui::test]
async fn a_failed_put_for_a_vanished_schedule_still_reports_the_error(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server
        .live
        .fail_schedule_put
        .store(true, AtomicOrdering::Release);
    server
        .live
        .hold_schedule_put
        .store(true, AtomicOrdering::Release);
    let switch = cx.debug_bounds("desktop-mail-auto-check").unwrap();
    cx.simulate_click(switch.center(), Modifiers::default());
    server.live.put_held.notified().await;
    mail.update(cx, |view, _| view.schedules.clear());
    server.live.release_put.notify_one();
    cx.condition(&mail, |view, _| !view.schedule_saving).await;
    mail.read_with(cx, |view, _| {
        assert_eq!(
            view.error.as_deref(),
            Some(
                "The mail server could not complete this request. Retry; already saved mail was retained."
            )
        );
    });
}

/// `\r\n` is one line break, so it becomes one space.
#[test]
fn one_line_maps_each_line_break_to_one_space() {
    assert_eq!(
        super::one_line("First\r\nSecond\nThird\rFourth").as_ref(),
        "First Second Third Fourth"
    );
    assert_eq!(super::one_line("Plain").as_ref(), "Plain");
}

/// Another thread opens at its top, not at the last thread's offset.
#[gpui::test]
async fn opening_another_thread_starts_its_reader_at_the_top(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox_with(cx, SPLIT, &names(&sixty())).await;
    long_message(&server);
    let mut other = server.live.thread.lock().unwrap().clone().unwrap();
    other.connected_mail.external_thread_id = "thread-b".into();
    server
        .live
        .others
        .lock()
        .unwrap()
        .insert("thread-b".into(), other);
    open_thread_a(&mail, cx).await;
    let reader = |view: &ConnectedInbox| view.reader_scroll.clone();
    wheel(cx, "desktop-mail-reader-scroll", -200.0);
    assert_eq!(offset_of(&mail, cx, reader), px(-200.0));

    // Read inside the update: a frame drawn while B loads is short enough
    // to clamp the offset, but a fast reply leaves no such frame.
    let opening = mail.update(cx, |view, cx| {
        view.action(Action::Thread("thread-b".into()), cx);
        view.reader_scroll.offset().y
    });
    assert_eq!(opening, px(0.0), "B opens at its top");
    cx.condition(&mail, |view, _| {
        !view.thread_loading
            && view
                .thread
                .as_ref()
                .is_some_and(|thread| thread.connected_mail.external_thread_id == "thread-b")
    })
    .await;
    cx.run_until_parked();
    assert_eq!(offset_of(&mail, cx, reader), px(0.0));
}

/// Focuses `external`'s row.
fn focus_row(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext, external: &str) {
    mail.update_in(cx, |view, window, cx| {
        let handle = view.row_focus.borrow()[external].clone();
        handle.focus(window, cx);
    });
    cx.run_until_parked();
}

/// The shown page without `removed`, at `revision`.
fn page_without(
    mail: &Entity<ConnectedInbox>,
    cx: &mut VisualTestContext,
    revision: i64,
    removed: &[&str],
) -> MailThreadsPage {
    let mut page = mail.read_with(cx, |view, _| view.rows.clone().unwrap());
    page.revision = revision;
    page.rows
        .retain(|row| !removed.contains(&row.external_id.as_str()));
    page.total_matches = u64::try_from(page.rows.len()).unwrap();
    page
}

/// A live update that removes the focused row passes focus to the row now
/// in its place, so the keyboard keeps working.
#[gpui::test]
async fn focus_on_a_removed_row_moves_to_the_row_in_its_place(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox_with(cx, SPLIT, &names(&sixty())).await;
    cx.update(|window, _| window.activate_window());
    focus_row(&mail, cx, "thread-05");
    let page = page_without(&mail, cx, 2, &["thread-05"]);
    mail.update(cx, |view, cx| view.apply_live_rows(page, false, cx));
    cx.run_until_parked();
    press(cx, "enter");
    mail.read_with(cx, |view, _| {
        assert_eq!(view.selected_thread.as_deref(), Some("thread-06"));
    });
}

/// Once the last row goes, the list itself keeps focus.
#[gpui::test]
async fn focus_stays_on_the_list_when_its_last_row_goes(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox_with(cx, SPLIT, &["thread-a", "thread-b"]).await;
    cx.update(|window, _| window.activate_window());
    focus_row(&mail, cx, "thread-b");
    let page = page_without(&mail, cx, 2, &["thread-a", "thread-b"]);
    mail.update(cx, |view, cx| view.apply_live_rows(page, false, cx));
    cx.run_until_parked();
    let focused = mail.update_in(cx, |view, window, _| view.list_focus.is_focused(window));
    assert!(focused, "the empty list has focus");
}

/// Page 2 of sixty threads in `pane`, scrolled so thread-20 is first, then
/// a hint that changes it: "New mail" shows in view, above the rows, and
/// no row in view moves.
async fn new_mail_on_a_scrolled_page_two(cx: &mut TestAppContext, pane: Pane) {
    let threads = sixty();
    let window = match pane {
        Pane::List => SPLIT,
        Pane::Page => SINGLE,
    };
    let (mail, server, cx) = live_inbox_with(cx, window, &names(&threads)).await;
    if matches!(pane, Pane::List) {
        open_thread_a(&mail, cx).await;
    }
    server.live.rows.lock().unwrap().total_matches = 100;
    mail.update(cx, |view, cx| view.action(Action::Page(1), cx));
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.page == 1)
    })
    .await;
    cx.run_until_parked();
    scroll_row_to_top(&mail, cx, pane, "thread-20");
    let view = cx.debug_bounds(pane.selector()).unwrap();
    let in_view: Vec<_> = threads
        .iter()
        .filter_map(|id| {
            let row = cx.debug_bounds(row_selector(id))?;
            (row.bottom() > view.top() && row.top() < view.bottom()).then(|| (id.clone(), row))
        })
        .collect();
    assert!(in_view.len() > 3, "{in_view:?}");

    serve(&server, 2, &names(&with_new(&["new-0"], &threads)));
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail && !view.live.in_flight)
        .await;
    cx.run_until_parked();
    for (id, before) in &in_view {
        let after = cx.debug_bounds(row_selector(id)).unwrap();
        assert_near(after.top(), before.top(), id);
    }
    let button = cx
        .debug_bounds("desktop-mail-new-mail")
        .expect("New mail is offered");
    let pane_now = cx.debug_bounds(pane.selector()).unwrap();
    let window = cx.update(|window, _| window.viewport_size());
    assert!(
        button.top() >= px(0.0) && button.bottom() <= pane_now.top(),
        "New mail {button:?} shows above the rows in {pane_now:?}"
    );
    assert!(button.right() <= window.width);
}

#[gpui::test]
async fn new_mail_on_page_two_moves_no_row_in_single_view(cx: &mut TestAppContext) {
    new_mail_on_a_scrolled_page_two(cx, Pane::Page).await;
}

#[gpui::test]
async fn new_mail_on_page_two_moves_no_row_in_split_view(cx: &mut TestAppContext) {
    new_mail_on_a_scrolled_page_two(cx, Pane::List).await;
}

/// Tab reaches "New mail" before the account chips and the rows.
#[gpui::test]
async fn new_mail_comes_before_the_rows_by_keyboard(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox_with(cx, SINGLE, &names(&sixty())).await;
    mail.update_in(cx, |view, window, cx| {
        view.query
            .update(cx, |input, cx| input.set_value("zoë", window, cx));
        view.action(Action::Search, cx);
    });
    cx.condition(&mail, |view, _| !view.test_loading()).await;
    serve(&server, 2, &names(&with_new(&["new-0"], &sixty())));
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail && !view.live.in_flight)
        .await;
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    // The header's last button, then Tab.
    let sync = cx.debug_bounds("desktop-mail-sync-outlook").unwrap();
    cx.simulate_mouse_down(sync.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    press(cx, "tab");
    press(cx, "enter");
    cx.condition(&mail, |view, _| !view.test_loading()).await;
    mail.read_with(cx, |view, _| {
        assert_eq!(view.applied_query, "", "Enter pressed New mail");
        assert!(!view.live.new_mail);
    });
}

/// The reader's notice for a removed thread moves nothing in the reader.
async fn removed_notice_moves_nothing(cx: &mut TestAppContext, split: bool) {
    let (mail, server, cx) =
        live_inbox_with(cx, if split { SPLIT } else { SINGLE }, &names(&sixty())).await;
    long_message(&server);
    open_thread_a(&mail, cx).await;
    let scroll = if split {
        "desktop-mail-reader-scroll"
    } else {
        "desktop-mail-scroll"
    };
    wheel(cx, scroll, -200.0);
    let body = cx.debug_bounds("desktop-mail-message-body").unwrap();

    *server.live.thread.lock().unwrap() = None;
    serve(&server, 2, &["thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.live.removed_notice.is_some() && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    let after = cx.debug_bounds("desktop-mail-message-body").unwrap();
    assert_near(after.top(), body.top(), "the message");
    let notice = cx
        .debug_bounds("desktop-mail-thread-removed")
        .expect("the notice shows");
    let pane = cx.debug_bounds(scroll).unwrap();
    assert!(
        notice.top() >= px(0.0) && notice.bottom() <= pane.top(),
        "the notice {notice:?} shows above the reader {pane:?}"
    );
}

#[gpui::test]
async fn the_removed_notice_moves_nothing_in_split_view(cx: &mut TestAppContext) {
    removed_notice_moves_nothing(cx, true).await;
}

#[gpui::test]
async fn the_removed_notice_moves_nothing_in_single_view(cx: &mut TestAppContext) {
    removed_notice_moves_nothing(cx, false).await;
}

/// The Email view on mailbox-a with `threads` loaded and no event stream.
async fn loaded_inbox<'a>(
    cx: &'a mut TestAppContext,
    threads: &[&str],
) -> (Entity<ConnectedInbox>, Server, &'a mut VisualTestContext) {
    loaded_inbox_with(cx, (1600.0, 1000.0), threads).await
}

/// The same in a `width` by `height` window.
async fn loaded_inbox_with<'a>(
    cx: &'a mut TestAppContext,
    (width, height): (f32, f32),
    threads: &[&str],
) -> (Entity<ConnectedInbox>, Server, &'a mut VisualTestContext) {
    // HTTP and the stream use the real Tokio clock.
    cx.executor().allow_parking();
    let (workspace, cx) = super::super::performance_tests::fixture(cx);
    cx.simulate_resize(size(px(width), px(height)));
    let server = workspace.update(cx, |workspace, cx| {
        let server = Server::new(&cx.global::<DesktopState>().runtime);
        serve(&server, 1, threads);
        add_mailbox_b(&server);
        let client = ServerClient::new(&server.base, &server.base).unwrap();
        workspace.connected_inbox.update(cx, |view, cx| {
            view.set_test_client(client);
            view.live.counts.set_every(std::time::Duration::ZERO);
            view.refresh(cx);
        });
        workspace.active_view = AppView::Inbox;
        workspace.inbox_mail_visible = true;
        cx.notify();
        server
    });
    let mail = workspace.read_with(cx, |workspace, _| workspace.connected_inbox.clone());
    cx.condition(&mail, |view, _| view.rows.is_some() && !view.test_loading())
        .await;
    cx.run_until_parked();
    (mail, server, cx)
}

/// A second account, listed after mailbox-a, so mailbox-a stays chosen.
fn add_mailbox_b(server: &Server) {
    let mut snapshot = server.live.mailboxes.lock().unwrap();
    let mut b = snapshot.mailboxes[0].clone();
    b.mailbox_id = "mailbox-b".into();
    b.account_label = "b@example.test".into();
    snapshot.mailboxes.push(b);
}

/// A sync that commits while the stream is still connecting (the server
/// was not up yet) shows once the stream first opens.
#[gpui::test]
async fn a_change_before_the_stream_first_opens_shows_once_it_opens(cx: &mut TestAppContext) {
    let (mail, server, cx) = loaded_inbox(cx, &["thread-a", "thread-b"]).await;
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    mail.update(cx, |view, cx| view.start_live_updates(cx));
    server.live.stream_opened.notified().await;
    drain(&server, &mail, cx).await;
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert_eq!(
        shown(&mail, cx),
        (
            2,
            ["thread-c", "thread-a", "thread-b"]
                .map(String::from)
                .to_vec()
        )
    );
    assert!(cx.debug_bounds(row_selector("thread-c")).is_some());
}

/// A server whose revisions start over (a new cache) is followed after a
/// reconnect, and later hints count from its revisions.
#[gpui::test]
async fn a_server_whose_revisions_start_over_is_followed_after_a_reconnect(
    cx: &mut TestAppContext,
) {
    let (mail, server, cx) = live_inbox(cx).await;
    let ten = ["thread-c", "thread-a", "thread-b"].map(String::from);
    hint(&server, &mail, cx, 10, &ten).await;
    serve(&server, 2, &["thread-d"]);
    server.live.push(&MailStreamEvent::StreamOpened);
    drain(&server, &mail, cx).await;
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx), (2, vec!["thread-d".to_owned()]));
    let three = ["thread-e", "thread-d"].map(String::from);
    hint(&server, &mail, cx, 3, &three).await;
    assert!(cx.debug_bounds(row_selector("thread-e")).is_some());
}

/// Three failed connections in a row say live updates are unavailable; the
/// next `stream_opened` takes that back.
#[gpui::test]
async fn a_stream_that_keeps_failing_says_so_until_it_opens(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox(cx).await;
    let shown = |mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext| {
        mail.read_with(cx, |view, _| view.live_unavailable())
    };
    for _ in 0..2 {
        mail.update(cx, |view, cx| {
            view.on_stream_message(SseMessage::Disconnected, cx);
        });
    }
    assert!(!shown(&mail, cx));
    mail.update(cx, |view, cx| {
        view.on_stream_message(SseMessage::Disconnected, cx);
    });
    assert!(shown(&mail, cx));
    mail.update(cx, |view, cx| {
        view.on_stream_message(SseMessage::Event(MailStreamEvent::StreamOpened), cx);
    });
    assert!(!shown(&mail, cx));

    // A connection that opened and dropped starts the count again.
    for _ in 0..2 {
        mail.update(cx, |view, cx| {
            view.on_stream_message(SseMessage::Disconnected, cx);
        });
    }
    assert!(!shown(&mail, cx));
}

/// Page 2 of a hundred threads, the fixture's two shown.
async fn on_page_two(
    cx: &mut TestAppContext,
) -> (Entity<ConnectedInbox>, Server, &mut VisualTestContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server.live.rows.lock().unwrap().total_matches = 100;
    mail.update(cx, |view, cx| view.action(Action::Page(1), cx));
    cx.condition(&mail, |view, _| {
        !view.test_loading() && view.rows.as_ref().is_some_and(|rows| rows.page == 1)
    })
    .await;
    cx.run_until_parked();
    (mail, server, cx)
}

/// On page 2 a reconnect, or a change that leaves page 2 as it was, reads
/// page 2 once to compare and shows no "New mail".
#[gpui::test]
async fn a_check_that_leaves_page_two_as_it_was_shows_no_new_mail(cx: &mut TestAppContext) {
    let (mail, server, cx) = on_page_two(cx).await;
    let before = shown(&mail, cx);
    let browses = server.browse_count();

    server.live.push(&MailStreamEvent::StreamOpened);
    drain(&server, &mail, cx).await;
    assert!(
        !mail.read_with(cx, |view, _| view.live.new_mail),
        "a reconnect"
    );
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    assert_eq!(server.browse_count() - browses, 1, "read once to compare");

    // Another page changed: page 2's rows and total are the same.
    server.live.rows.lock().unwrap().revision = 2;
    server.live.push(&changed(2));
    drain(&server, &mail, cx).await;
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert_eq!(server.browse_count() - browses, 2);
    mail.read_with(cx, |view, _| {
        assert!(!view.live.new_mail, "page 2 is unchanged");
        assert!(!view.test_loading());
    });
    assert_eq!(shown(&mail, cx).1, before.1);
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_none());
}

/// A thread added on page 1 moves page 2's rows along, so page 2 offers
/// "New mail" and keeps the rows it shows.
#[gpui::test]
async fn a_thread_added_on_page_one_offers_new_mail_on_page_two(cx: &mut TestAppContext) {
    let (mail, server, cx) = on_page_two(cx).await;
    let before = shown(&mail, cx);
    serve(&server, 2, &["thread-b", "thread-c"]);
    server.live.rows.lock().unwrap().total_matches = 101;
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail && !view.live.in_flight)
        .await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx), before, "the rows stay put");
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_some());
}

fn threads_in(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext, mailbox: &str) -> u64 {
    mail.read_with(cx, |view, _| {
        view.snapshot
            .as_ref()
            .and_then(|snapshot| {
                snapshot
                    .mailboxes
                    .iter()
                    .find(|row| row.mailbox_id == mailbox)
            })
            .map(|row| row.threads)
            .unwrap()
    })
}

/// A hint for another account updates its chip's count, and one for the
/// shown account updates that chip; neither touches the rows or the
/// selection.
#[gpui::test]
async fn hints_keep_the_account_chip_counts_current(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    open_thread_a(&mail, cx).await;
    let rows = shown(&mail, cx);
    let browses = server.browse_count();
    server.live.set_counts("mailbox-b", 5, 7);
    server.live.push(&changed_in("mailbox-b", 5));
    cx.condition(&mail, |view, _| {
        view.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .mailboxes
                .iter()
                .any(|row| row.mailbox_id == "mailbox-b" && row.threads == 7)
        })
    })
    .await;
    cx.run_until_parked();
    assert_eq!(shown(&mail, cx), rows, "the rows stay");
    assert_eq!(server.browse_count(), browses, "no rows are read");
    mail.read_with(cx, |view, _| {
        assert_eq!(view.mailbox.as_deref(), Some("mailbox-a"));
        assert_eq!(view.selected_thread.as_deref(), Some("thread-a"));
    });

    server.live.set_counts("mailbox-a", 2, 9);
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .mailboxes
                .iter()
                .any(|row| row.mailbox_id == "mailbox-a" && row.threads == 9)
        })
    })
    .await;
    assert_eq!(threads_in(&mail, cx, "mailbox-b"), 7);
}

/// Counts are read at most once per interval: a burst of hints makes one
/// read at once and one more an interval later, which covers the rest.
#[gpui::test]
async fn account_counts_are_read_at_most_once_an_interval(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    let every = std::time::Duration::from_millis(300);
    mail.update(cx, |view, _| view.live.counts.set_every(every));
    let reads = server.mailbox_reads();
    let start = std::time::Instant::now();
    server.live.set_counts("mailbox-b", 10, 10);
    server.live.push(&changed_in("mailbox-b", 10));
    cx.condition(&mail, |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == 10)
    })
    .await;
    for revision in 11..=13 {
        server
            .live
            .set_counts("mailbox-b", revision, revision.unsigned_abs());
        server.live.push(&changed_in("mailbox-b", revision));
    }
    cx.condition(&mail, |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == 13)
    })
    .await;
    assert!(start.elapsed() >= every, "{:?}", start.elapsed());
    assert_eq!(server.mailbox_reads() - reads, 2);
}

/// An Email view built the way the app builds it starts its own stream.
#[gpui::test]
async fn the_view_the_app_builds_follows_the_stream(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let (workspace, cx) = super::super::performance_tests::fixture(cx);
    cx.simulate_resize(size(px(1600.0), px(1000.0)));
    let server = workspace.update_in(cx, |workspace, window, cx| {
        use gpui::AppContext as _;
        let server = Server::new(&cx.global::<DesktopState>().runtime);
        serve(&server, 1, &["thread-a", "thread-b"]);
        let client = ServerClient::new(&server.base, &server.base).unwrap();
        cx.set_global(super::live::StreamInTests);
        workspace.connected_inbox = cx.new(|cx| ConnectedInbox::new(client, window, cx));
        workspace
            .connected_inbox
            .update(cx, |view, cx| view.refresh(cx));
        workspace.active_view = AppView::Inbox;
        workspace.inbox_mail_visible = true;
        cx.notify();
        server
    });
    let mail = workspace.read_with(cx, |workspace, _| workspace.connected_inbox.clone());
    server.live.stream_opened.notified().await;
    let requests = server.requests.clone();
    cx.condition(&mail, move |view, _| {
        let browses = requests
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.starts_with("GET /api/mail/mailboxes/mailbox-a/threads?"))
            .count();
        browses == 2 && !view.test_loading() && !view.live.in_flight && !view.live.queued
    })
    .await;
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.rows.as_ref().is_some_and(|rows| rows.revision == 2) && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds(row_selector("thread-c")).is_some());
}

/// Tall windows, so a short page or thread doesn't fill its scroll.
const SINGLE_TALL: (f32, f32) = (800.0, 1400.0);
const SPLIT_TALL: (f32, f32) = (1280.0, 1400.0);

/// Where the last frame drew each of `selectors`.
fn tops(cx: &mut VisualTestContext, selectors: &[&'static str]) -> Vec<Pixels> {
    selectors
        .iter()
        .map(|selector| {
            cx.debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is drawn"))
                .top()
        })
        .collect()
}

fn assert_tops(cx: &mut VisualTestContext, selectors: &[&'static str], before: &[Pixels]) {
    for ((selector, before), after) in selectors.iter().zip(before).zip(tops(cx, selectors)) {
        assert_near(after, *before, selector);
    }
}

/// Applies a search; the fixture serves the same rows for it.
async fn search(mail: &Entity<ConnectedInbox>, cx: &mut VisualTestContext) {
    mail.update_in(cx, |view, window, cx| {
        view.query
            .update(cx, |input, cx| input.set_value("zoë", window, cx));
        view.action(Action::Search, cx);
    });
    cx.condition(mail, |view, _| !view.test_loading()).await;
    cx.run_until_parked();
}

/// A search with two results, too few to scroll, beside thread-a in split
/// view: a hint that changes them offers New mail and moves no row.
async fn new_mail_on_a_short_search(cx: &mut TestAppContext, split: bool) {
    let window = if split { SPLIT_TALL } else { SINGLE_TALL };
    let (mail, server, cx) = live_inbox_with(cx, window, &["thread-a", "thread-b"]).await;
    search(&mail, cx).await;
    if split {
        open_thread_a(&mail, cx).await;
        assert!(cx.debug_bounds("desktop-mail-list-scroll").is_some());
    }
    let rows = [row_selector("thread-a"), row_selector("thread-b")];
    let before = tops(cx, &rows);
    serve(&server, 2, &["thread-c", "thread-a", "thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail && !view.live.in_flight)
        .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_some());
    assert_tops(cx, &rows, &before);
}

#[gpui::test]
async fn new_mail_on_a_short_search_moves_no_row_in_single_view(cx: &mut TestAppContext) {
    new_mail_on_a_short_search(cx, false).await;
}

#[gpui::test]
async fn new_mail_on_a_short_search_moves_no_row_in_split_view(cx: &mut TestAppContext) {
    new_mail_on_a_short_search(cx, true).await;
}

/// thread-a keeps only its newest message.
fn one_message(server: &Server) {
    let mut thread = server.live.thread.lock().unwrap().clone().unwrap();
    let last = thread.conversation.messages.pop().unwrap();
    thread.conversation.messages = vec![last];
    let detail = thread.connected_mail.messages.pop().unwrap();
    thread.connected_mail.messages = vec![detail];
    *server.live.thread.lock().unwrap() = Some(thread);
}

/// A one-message thread, too short to scroll, removed upstream: its notice
/// moves nothing in the reader.
async fn removed_notice_in_a_short_thread(cx: &mut TestAppContext, split: bool) {
    let window = if split { SPLIT_TALL } else { SINGLE_TALL };
    let (mail, server, cx) = live_inbox_with(cx, window, &["thread-a", "thread-b"]).await;
    one_message(&server);
    open_thread_a(&mail, cx).await;
    let shown = ["desktop-mail-message-body"];
    let before = tops(cx, &shown);
    *server.live.thread.lock().unwrap() = None;
    serve(&server, 2, &["thread-b"]);
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| {
        view.live.removed_notice.is_some() && !view.live.in_flight
    })
    .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-mail-thread-removed").is_some());
    assert_tops(cx, &shown, &before);
}

#[gpui::test]
async fn the_removed_notice_moves_nothing_in_a_short_thread_in_single_view(
    cx: &mut TestAppContext,
) {
    removed_notice_in_a_short_thread(cx, false).await;
}

#[gpui::test]
async fn the_removed_notice_moves_nothing_in_a_short_thread_in_split_view(cx: &mut TestAppContext) {
    removed_notice_in_a_short_thread(cx, true).await;
}

/// Losing the server says live updates are unavailable, and getting it
/// back takes that back, without moving a row either time.
#[gpui::test]
async fn losing_the_server_moves_no_row(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox(cx).await;
    let rows = [row_selector("thread-a"), row_selector("thread-b")];
    let before = tops(cx, &rows);
    for _ in 0..3 {
        mail.update(cx, |view, cx| {
            view.on_stream_message(SseMessage::Disconnected, cx);
        });
        cx.run_until_parked();
        assert_tops(cx, &rows, &before);
    }
    let notice = cx
        .debug_bounds("desktop-mail-live-unavailable")
        .expect("the notice shows");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(notice.size.width > px(0.0) && notice.right() <= window.width);
    mail.update(cx, |view, cx| {
        view.on_stream_message(SseMessage::Event(MailStreamEvent::StreamOpened), cx);
    });
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert_tops(cx, &rows, &before);
    assert!(!unavailable_drawn(cx));
}

/// After a reconnect to a server whose revisions started over, the chips
/// follow its counts, and later hints count from its revisions.
#[gpui::test]
async fn chip_counts_follow_a_server_that_started_over(cx: &mut TestAppContext) {
    let (mail, server, cx) = live_inbox(cx).await;
    server.live.set_counts("mailbox-b", 10, 10);
    server.live.push(&changed_in("mailbox-b", 10));
    cx.condition(&mail, |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == 10)
    })
    .await;
    server.live.set_counts("mailbox-b", 2, 3);
    server.live.push(&MailStreamEvent::StreamOpened);
    cx.condition(&mail, |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == 3)
    })
    .await;
    server.live.set_counts("mailbox-b", 3, 4);
    server.live.push(&changed_in("mailbox-b", 3));
    cx.condition(&mail, |view, _| {
        view.snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.mailboxes[1].threads == 4)
    })
    .await;
}

/// Once page 2 offers New mail, later hints read page 2 no more.
#[gpui::test]
async fn page_two_is_compared_no_more_once_it_offers_new_mail(cx: &mut TestAppContext) {
    let (mail, server, cx) = on_page_two(cx).await;
    serve(&server, 2, &["thread-b", "thread-c"]);
    server.live.rows.lock().unwrap().total_matches = 101;
    server.live.push(&changed(2));
    cx.condition(&mail, |view, _| view.live.new_mail && !view.live.in_flight)
        .await;
    let browses = server.browse_count();
    serve(&server, 3, &["thread-c", "thread-d"]);
    server.live.rows.lock().unwrap().total_matches = 102;
    server.live.push(&changed(3));
    drain(&server, &mail, cx).await;
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert_eq!(server.browse_count(), browses);
    assert!(cx.debug_bounds("desktop-mail-new-mail").is_some());
}

/// An unreadable frame's notice outlasts a reconnect, which answers only
/// failed connections; Refresh takes it back.
#[gpui::test]
async fn a_reconnect_keeps_the_unreadable_frame_notice(cx: &mut TestAppContext) {
    let (mail, _server, cx) = live_inbox(cx).await;
    mail.update(cx, |view, cx| {
        view.on_stream_message(SseMessage::Undecodable, cx);
        view.on_stream_message(SseMessage::Event(MailStreamEvent::StreamOpened), cx);
    });
    cx.condition(&mail, |view, _| !view.live.in_flight && !view.live.queued)
        .await;
    cx.run_until_parked();
    assert!(unavailable_drawn(cx), "a reconnect leaves it");
    mail.update(cx, |view, cx| view.refresh(cx));
    cx.condition(&mail, |view, _| {
        !view.accounts_loading && !view.test_loading()
    })
    .await;
    cx.run_until_parked();
    assert!(!unavailable_drawn(cx), "Refresh takes it back");
}
