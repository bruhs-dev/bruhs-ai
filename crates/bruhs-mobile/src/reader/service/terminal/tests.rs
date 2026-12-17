use super::*;
use bruhs_models::mobile::MobileConsole;
use std::future::poll_fn;

fn device() -> MobileDevice {
    MobileDevice {
        id: Uuid::new_v4(),
        name: "Fixture".into(),
        revoked: false,
        expires_at_ms: i64::MAX,
        last_seen_ms: None,
        scopes: [
            MobileScope::Read,
            MobileScope::Terminal,
            MobileScope::TerminalInput,
        ]
        .into(),
    }
}

#[test]
fn terminal_observer_requires_the_same_unexpired_device_and_both_scopes() {
    let initial = device();
    let grant = Grant::initial(&initial, None).unwrap();
    assert_eq!(grant.control, cfg!(feature = "peel-actions"));
    for scope in [MobileScope::Read, MobileScope::Terminal] {
        let mut missing = initial.clone();
        missing.scopes.remove(&scope);
        assert!(Grant::initial(&missing, None).is_none());
        assert!(grant.revalidate(&missing).is_err());
    }
    for invalid in [
        device(),
        MobileDevice {
            id: Uuid::nil(),
            ..initial.clone()
        },
        MobileDevice {
            revoked: true,
            ..initial.clone()
        },
        MobileDevice {
            expires_at_ms: 0,
            ..initial.clone()
        },
    ] {
        assert!(grant.revalidate(&invalid).is_err());
    }
    assert!(Grant::initial(
        &MobileDevice {
            id: Uuid::nil(),
            ..initial.clone()
        },
        None
    )
    .is_none());
    assert!(Grant::initial(&initial, Some(0)).is_none());
    assert!(Grant { expiry: 0, ..grant }.revalidate(&initial).is_err());
}

#[test]
fn control_cannot_be_added_by_refresh_or_survive_a_downgrade() {
    let initial = device();
    let mut observer = initial.clone();
    observer.scopes.remove(&MobileScope::TerminalInput);
    let until = now_ms() + 60_000;
    let grant = Grant::initial(&initial, Some(until)).unwrap();
    let mut fresh = initial.clone();
    fresh.expires_at_ms = until - 1000;
    assert_eq!(grant.revalidate(&initial).unwrap().expiry, until);
    assert_eq!(
        grant.revalidate(&fresh).unwrap().expiry,
        fresh.expires_at_ms
    );
    assert!(!grant.revalidate(&observer).unwrap().control);
    assert!(
        !Grant::initial(&observer, None)
            .unwrap()
            .revalidate(&initial)
            .unwrap()
            .control
    );
}

fn stream(
    control: bool,
) -> (
    mpsc::Sender<Update>,
    TerminalFeed,
    tokio::sync::oneshot::Receiver<()>,
) {
    let (tx, receiver) = mpsc::channel(1);
    let (cancel, stopped) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let _cancel = cancel;
        std::future::pending::<()>().await;
    });
    let mut initial = device();
    if !control {
        initial.scopes.remove(&MobileScope::TerminalInput);
    }
    let grant = Grant::initial(&initial, None)
        .unwrap()
        .revalidate(&initial)
        .unwrap();
    let viewer = TerminalFeed {
        task,
        receiver,
        expiry: grant.expiry,
        grant: Arc::new(OnceLock::from(grant)),
        session: None,
        failure: None,
    };
    (tx, viewer, stopped)
}

fn console(session: Uuid, text: &str) -> Update {
    Ok(Some(TerminalDisplay::Controller(MobileConsole {
        session,
        text: text.into(),
    })))
}

#[tokio::test]
async fn terminal_observer_refuses_control_and_revocation_and_aborts_pending_work() {
    for invalid in [console(Uuid::new_v4(), "hidden"), Err(FeedError::Revoked)] {
        let (tx, mut viewer, stopped) = stream(false);
        tx.send(Ok(Some(TerminalDisplay::Observer("synthetic".into()))))
            .await
            .unwrap();
        assert_eq!(
            poll_fn(|cx| viewer.poll_frame(cx)).await,
            Ok(Some("synthetic".into()))
        );
        assert_eq!(viewer.session(), None);
        tx.send(Ok(None)).await.unwrap();
        assert_eq!(poll_fn(|cx| viewer.poll_frame(cx)).await, Ok(None));
        tx.send(invalid).await.unwrap();
        assert_eq!(
            poll_fn(|cx| viewer.poll_frame(cx)).await,
            Err(Failure::Access)
        );
        assert_eq!(viewer.session(), None);
        drop(viewer);
        assert!(tokio::time::timeout(Duration::from_secs(1), stopped)
            .await
            .unwrap()
            .is_err());
        assert!(tx.is_closed());
    }
}

#[cfg(feature = "peel-actions")]
#[tokio::test]
async fn session_tracks_only_the_latest_nonempty_live_controller_frame() {
    let (tx, mut viewer, _) = stream(true);
    for id in [Uuid::new_v4(), Uuid::new_v4()] {
        tx.send(console(id, "ready")).await.unwrap();
        assert!(viewer.session().is_none());
        assert_eq!(
            poll_fn(|cx| viewer.poll_frame(cx)).await,
            Ok(Some("ready".into()))
        );
        assert_eq!(viewer.session(), Some(id));
    }
    for blank in [Ok(None), console(Uuid::new_v4(), "")] {
        tx.send(blank).await.unwrap();
        assert!(viewer.session().is_none());
        assert_eq!(poll_fn(|cx| viewer.poll_frame(cx)).await, Ok(None));
        assert!(viewer.session().is_none());
    }
    tx.send(console(Uuid::new_v4(), "latest")).await.unwrap();
    assert!(poll_fn(|cx| viewer.poll_frame(cx)).await.is_ok());
    drop(tx);
    assert!(viewer.session().is_none());
    assert_eq!(
        poll_fn(|cx| viewer.poll_frame(cx)).await,
        Err(Failure::Unavailable)
    );
}

#[cfg(feature = "peel-actions")]
#[tokio::test]
async fn expired_revoked_mixed_or_ambiguous_feed_cannot_resume_control() {
    for (invalid, reason) in [
        (
            Ok(Some(TerminalDisplay::Observer("mixed".into()))),
            Failure::Access,
        ),
        (console(Uuid::nil(), "ambiguous"), Failure::Access),
        (
            console(Uuid::new_v4(), &"x".repeat(RESPONSE_BYTES + 1)),
            Failure::Unavailable,
        ),
        (Err(FeedError::Revoked), Failure::Access),
        (Err(FeedError::Retry), Failure::Unavailable),
    ] {
        let (tx, mut viewer, _) = stream(true);
        let id = Uuid::new_v4();
        tx.send(console(id, "ready")).await.unwrap();
        assert!(poll_fn(|cx| viewer.poll_frame(cx)).await.is_ok());
        assert_eq!(viewer.session(), Some(id));
        tx.send(invalid).await.unwrap();
        assert_eq!(viewer.session(), None);
        assert_eq!(poll_fn(|cx| viewer.poll_frame(cx)).await, Err(reason));
        assert_eq!(viewer.session(), None);
        assert_eq!(poll_fn(|cx| viewer.poll_frame(cx)).await, Err(reason));
    }
    let (tx, mut viewer, _) = stream(true);
    tx.send(console(Uuid::new_v4(), "expired")).await.unwrap();
    assert!(poll_fn(|cx| viewer.poll_frame(cx)).await.is_ok());
    viewer.expiry = 0;
    assert_eq!(viewer.session(), None);
    assert_eq!(
        poll_fn(|cx| viewer.poll_frame(cx)).await,
        Err(Failure::Access)
    );
}
