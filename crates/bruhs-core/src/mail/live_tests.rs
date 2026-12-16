//! Hints that a committed sync page changed a mailbox's threads.

use super::{recovery_tests::Rig, MailboxRevision, SyncBatch};
use bruhs_models::{
    connections::ServiceProvider,
    mail::{MailStreamEvent, MAIL_EVENTS_STREAM},
};
use std::sync::atomic::Ordering::SeqCst;
use tokio::sync::broadcast::error::TryRecvError;

async fn seeded() -> Rig {
    let rig = Rig::new(ServiceProvider::Gmail).await;
    rig.seed().await;
    rig
}

#[tokio::test]
async fn a_sync_page_that_saves_threads_announces_the_new_revision() {
    let rig = seeded().await;
    let mut rx = rig.runtime.subscribe_mailbox_changes();
    let page = rig.sync().await.unwrap();
    assert_eq!(page.threads_updated, 1);
    assert_eq!(
        rx.try_recv().unwrap(),
        MailboxRevision {
            mailbox_id: rig.mailbox.as_str().into(),
            revision: page.revision
        }
    );
    assert_eq!(rx.try_recv().unwrap_err(), TryRecvError::Empty);
}

#[tokio::test]
async fn a_page_that_changes_no_threads_announces_nothing() {
    let rig = seeded().await;
    rig.script.no_changes.store(true, SeqCst);
    let mut rx = rig.runtime.subscribe_mailbox_changes();
    let page = rig.sync().await.unwrap();
    assert_eq!(page.threads_updated, 0);
    assert_eq!(rx.try_recv().unwrap_err(), TryRecvError::Empty);
}

#[tokio::test]
async fn draft_saves_announce_nothing() {
    let rig = seeded().await;
    let mut rx = rig.runtime.subscribe_mailbox_changes();
    let session = rig
        .runtime
        .session(&rig.connections, ServiceProvider::Gmail, rig.connection)
        .await
        .unwrap();
    let draft = rig.mailbox.draft("another", None).unwrap();
    session
        .save_draft(draft.clone(), 0, r#"{"body":"Private draft"}"#.into())
        .await
        .unwrap();
    drop(session);
    assert!(rig.runtime.cached_draft(draft).await.unwrap().is_some());
    assert_eq!(rx.try_recv().unwrap_err(), TryRecvError::Empty);
}

#[tokio::test]
async fn a_completed_full_scan_announces_even_without_upserts() {
    let rig = seeded().await;
    let session = rig
        .runtime
        .session(&rig.connections, ServiceProvider::Gmail, rig.connection)
        .await
        .unwrap();
    let mut rx = rig.runtime.subscribe_mailbox_changes();
    let batch = SyncBatch {
        upserts: Vec::new(),
        confirmed_deleted: Vec::new(),
        cursor: None,
    };
    let revision = session.revision().await.unwrap();
    let after = session
        .apply_full_sync_page(revision, batch, "scan".into(), true)
        .await
        .unwrap();
    drop(session);
    assert_eq!(
        rx.try_recv().unwrap(),
        MailboxRevision {
            mailbox_id: rig.mailbox.as_str().into(),
            revision: after
        }
    );
    assert_eq!(rx.try_recv().unwrap_err(), TryRecvError::Empty);
}

#[test]
fn mail_stream_events_use_the_documented_json() {
    assert_eq!(MAIL_EVENTS_STREAM, "/api/mail/events/stream");
    assert_eq!(
        serde_json::to_string(&MailStreamEvent::StreamOpened).unwrap(),
        r#"{"kind":"stream_opened"}"#
    );
    let changed = MailStreamEvent::MailboxChanged(MailboxRevision {
        mailbox_id: "m".into(),
        revision: 3,
    });
    let json = serde_json::to_string(&changed).unwrap();
    assert_eq!(
        json,
        r#"{"kind":"mailbox_changed","mailbox_id":"m","revision":3}"#
    );
    assert_eq!(
        serde_json::from_str::<MailStreamEvent>(&json).unwrap(),
        changed
    );
}
