use super::super::tests::{accounts, answer, body, desktop, items, launch, NEWEST};
use super::*;
use bruhs_models::{
    connections::ServiceProvider::{Gmail, Outlook},
    mail::{MailCheckState, MailScanState, MailSyncResult},
};
use peel::{Input, Session};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn connection(provider: ServiceProvider, mailbox: &str) -> ServiceConnection {
    ServiceConnection {
        id: Some(format!("fresh-{mailbox}")),
        provider,
        account: None,
        configured: true,
        scopes: vec![],
        state: ConnectionState::Connected,
        mailbox_id: Some(mailbox.into()),
    }
}

fn progress(host: &str, mailbox: &str, caught_up: bool) -> InboxData {
    InboxData {
        synced: Some(MailSyncResult {
            host_id: host.into(),
            mailbox_id: mailbox.into(),
            revision: 2,
            threads_updated: 2,
            full_scan_complete: caught_up,
            caught_up,
        }),
        ..Default::default()
    }
}

fn settle(ui: &mut Session<Sidebar>) {
    for _ in 0..8 {
        ui.poll_local(|| {});
    }
}

#[test]
fn connected_inbox_restart_and_stop_apply_only_at_page_boundaries_and_keep_the_reader() {
    let pages = Rc::new(RefCell::new(Vec::new()));
    let submitted = pages.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::ResolveMail {
            provider: Gmail,
            mailbox,
        } => {
            assert_eq!(mailbox.as_deref(), Some("a"));
            InboxData {
                mail: Some(vec![connection(Gmail, "a")]),
                ..Default::default()
            }
        }
        InboxRequest::SyncSaved {
            host,
            provider: Gmail,
            mailbox,
            connection,
            restart,
        } => {
            assert_eq!(host, "host");
            assert_eq!(mailbox.as_deref(), Some("a"));
            assert_eq!(connection, "fresh-a");
            submitted.borrow_mut().push(restart);
            progress("host", "a", false)
        }
        _ => answer(request),
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-restart", Input::Activate));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert!(ui.input("mail-stop", Input::Activate));
    settle(&mut ui);
    assert_eq!(&*pages.borrow(), &[true, false]);
    assert!(ui
        .node("mail-notice")
        .unwrap()
        .control
        .name()
        .contains("stopped"));
    assert!(body(&ui).text().ends_with(NEWEST));
}

#[test]
fn connected_inbox_never_syncs_another_account_or_a_stale_connection() {
    for mut current in [
        connection(Gmail, "other"),
        connection(Outlook, "a"),
        connection(Gmail, "a"),
    ] {
        if current.provider == Gmail && current.mailbox_id.as_deref() == Some("a") {
            current.state = ConnectionState::NeedsSignIn;
        }
        let mut ui = desktop(move |request| match request {
            InboxRequest::ResolveMail { .. } => InboxData {
                mail: Some(vec![current.clone()]),
                ..Default::default()
            },
            _ => answer(request),
        });
        launch(&mut ui);
        assert!(ui.input("mail-sync", Input::Activate));
        settle(&mut ui);
        assert!(ui
            .node("mail-notice")
            .unwrap()
            .control
            .name()
            .contains("Connect Gmail"));
        assert!(ui.node(THREADS).is_some());
    }
}

#[test]
fn connected_inbox_prefers_uncached_outlook_and_stops_on_wrong_host_reply() {
    let submissions = Rc::new(Cell::new(0));
    let sent = submissions.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::ResolveMail {
            provider: Outlook,
            mailbox: None,
        } => InboxData {
            mail: Some(vec![connection(Outlook, "b"), connection(Outlook, "c")]),
            ..Default::default()
        },
        InboxRequest::SyncSaved {
            provider: Outlook,
            host,
            connection,
            restart: false,
            ..
        } => {
            assert_eq!(host, "host");
            assert_eq!(connection, "fresh-c");
            sent.set(sent.get() + 1);
            progress("wrong-host", "c", false)
        }
        _ => answer(request),
    });
    launch(&mut ui);
    assert!(ui.input("mail-sync-outlook", Input::Activate));
    settle(&mut ui);
    assert_eq!(submissions.get(), 1);
    assert!(ui
        .node("mail-notice")
        .unwrap()
        .control
        .name()
        .contains("changed"));
}

#[test]
fn connected_inbox_failed_automatic_check_change_reads_back_without_replaying() {
    let submissions = Rc::new(Cell::new(0));
    let sent = submissions.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::Mailboxes => InboxData {
            schedules: vec![MailSyncSchedule {
                mailbox_id: "a".into(),
                provider: Gmail,
                account: None,
                automatic: true,
                active: true,
                scan: MailScanState::Complete,
                state: MailCheckState::Waiting,
                last_check_ms: None,
                next_check_ms: None,
                last_error: None,
            }],
            ..answer(request)
        },
        InboxRequest::SetAutomatic {
            provider: Gmail,
            host,
            mailbox,
            automatic: false,
        } => {
            assert_eq!(host, "host");
            assert_eq!(mailbox, "a");
            sent.set(sent.get() + 1);
            InboxData {
                error: Some("Connection lost".into()),
                ..Default::default()
            }
        }
        _ => answer(request),
    });
    launch(&mut ui);
    assert_eq!(
        ui.node("mail-automatic").unwrap().control.name(),
        "Auto-check on"
    );
    assert!(ui.input("mail-automatic", Input::Activate));
    assert_eq!(
        ui.node("mail-automatic").unwrap().control.name(),
        "Auto-check off"
    );
    assert!(!ui.input("mail-automatic", Input::Activate));
    settle(&mut ui);
    assert_eq!(submissions.get(), 1);
    assert_eq!(
        ui.node("mail-notice").unwrap().control.name(),
        "Connection lost"
    );
    assert_eq!(
        ui.node("mail-automatic").unwrap().control.name(),
        "Auto-check on"
    );
}

#[test]
fn connected_inbox_only_removes_a_confirmed_disconnected_mailbox() {
    let removed = Rc::new(Cell::new(false));
    let deleted = removed.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::Mailboxes => {
            let mut held = connection(Gmail, "a");
            held.state = ConnectionState::NeedsSignIn;
            InboxData {
                mail: Some(vec![held]),
                ..accounts("host", if deleted.get() { &["a"] } else { &["a", "b"] })
            }
        }
        InboxRequest::RemoveSaved { host, mailbox } => {
            assert_eq!(host, "host");
            assert_eq!(mailbox, "b");
            assert!(!deleted.replace(true));
            InboxData {
                removed: true,
                ..Default::default()
            }
        }
        _ => answer(request),
    });
    launch(&mut ui);
    assert!(ui.node("mail-remove").is_none());
    let a = items(&ui, "mail-accounts")[0].id;
    let b = items(&ui, "mail-accounts")[1].id;
    for id in [b, a, b] {
        assert!(ui.input("mail-accounts", Input::Open(id)));
        settle(&mut ui);
        assert!(ui.node("mail-confirm").is_none());
        if id == b {
            assert!(ui.input("mail-remove", Input::Activate));
            assert_eq!(ui.take_focus(), Some("mail-keep"));
            assert!(ui
                .node("mail-question")
                .unwrap()
                .control
                .name()
                .contains("b@example.test"));
        }
    }
    assert!(ui.input("mail-keep", Input::Activate));
    assert!(!removed.get());
    assert!(ui.input("mail-remove", Input::Activate));
    assert!(ui.input("mail-confirm", Input::Activate));
    settle(&mut ui);
    assert!(removed.get());
    assert_eq!(items(&ui, "mail-accounts").len(), 1);
    assert!(ui.node("mail-remove").is_none());
}

#[test]
fn connected_inbox_disconnect_mid_sync_keeps_the_reader_until_an_explicit_retry() {
    let sent = Rc::new(Cell::new(0));
    let calls = sent.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::ResolveMail {
            provider: Gmail,
            mailbox,
        } => {
            assert_eq!(mailbox.as_deref(), Some("a"));
            let mut row = connection(Gmail, "a");
            if calls.get() == 2 {
                row.id = Some("reconnected".into());
            }
            InboxData {
                mail: Some(vec![row]),
                ..Default::default()
            }
        }
        InboxRequest::SyncSaved {
            host,
            provider: Gmail,
            mailbox,
            connection,
            restart,
        } => {
            assert_eq!(host, "host");
            assert_eq!(mailbox.as_deref(), Some("a"));
            assert!(!restart);
            calls.set(calls.get() + 1);
            match calls.get() {
                1 => progress("host", "a", false),
                2 => InboxData {
                    error: Some("Reconnect this account.".into()),
                    ..Default::default()
                },
                3 => {
                    assert_eq!(connection, "reconnected");
                    progress("host", "a", true)
                }
                _ => panic!("No automatic retry"),
            }
        }
        InboxRequest::Mailboxes if calls.get() == 2 => InboxData {
            error: Some("Offline".into()),
            ..Default::default()
        },
        _ => answer(request),
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-sync", Input::Activate));
    settle(&mut ui);
    assert_eq!(sent.get(), 2);
    assert!(
        ui.node("mail-body").is_some(),
        "A failed sync hid the saved reader before reconnect"
    );
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui
        .node("mail-notice")
        .unwrap()
        .control
        .name()
        .starts_with("Reconnect"));
    assert!(ui.input("mail-sync", Input::Activate));
    settle(&mut ui);
    assert_eq!(sent.get(), 3);
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(ui
        .node("mail-notice")
        .unwrap()
        .control
        .name()
        .contains("finished"));
}
