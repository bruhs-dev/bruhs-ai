use super::*;
use bruhs_models::Uuid;
use std::future::poll_fn;

fn device() -> MobileDevice {
    MobileDevice {
        id: Uuid::from_u128(9),
        name: "Fixture".into(),
        revoked: false,
        expires_at_ms: i64::MAX,
        last_seen_ms: None,
        scopes: [MobileScope::Read].into(),
    }
}

#[test]
fn thread_feed_revalidates_the_read_grant_without_extending_it() {
    let mut initial = device();
    initial.expires_at_ms -= 10;
    assert_eq!(expiry(&initial, &device(), None), Ok(initial.expires_at_ms));
    assert_eq!(expiry(&device(), &initial, None), Ok(initial.expires_at_ms));
    assert_eq!(
        expiry(&device(), &initial, Some(i64::MAX - 20)),
        Ok(i64::MAX - 20)
    );
    assert_eq!(expiry(&initial, &device(), Some(1)), Err(Failure::Access));
    for invalid in [
        MobileDevice {
            id: Uuid::nil(),
            ..device()
        },
        MobileDevice {
            id: Uuid::from_u128(8),
            ..device()
        },
        MobileDevice {
            revoked: true,
            ..device()
        },
        MobileDevice {
            expires_at_ms: 0,
            ..device()
        },
        MobileDevice {
            scopes: Default::default(),
            ..device()
        },
    ] {
        assert_eq!(expiry(&initial, &invalid, None), Err(Failure::Access));
        assert_eq!(expiry(&invalid, &initial, None), Err(Failure::Access));
    }
}

#[tokio::test]
async fn thread_feed_rejects_buffered_pages_after_expiry_and_aborts_on_drop() {
    let page = || {
        serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[],"model":"","queued_prompts":0,"laptop_action_required":false
    })).unwrap()
    };
    for expiry in [0, i64::MAX] {
        let (tx, receiver) = mpsc::channel(1);
        let task = tokio::spawn(std::future::pending());
        let abort = task.abort_handle();
        let mut feed = Subscription {
            task,
            receiver,
            expiry: Arc::new(OnceLock::from(expiry)),
        };
        tx.try_send(Ok(page())).unwrap();
        assert!(tx.try_send(Ok(page())).is_err());
        let received = poll_fn(|cx| feed.poll_frame(cx)).await;
        if expiry == 0 {
            assert_eq!(received.unwrap_err(), Failure::Access);
        } else {
            assert_eq!(received.unwrap().thread.id, "test");
        }
        tx.try_send(Err(FeedError::Revoked)).unwrap();
        assert_eq!(
            poll_fn(|cx| feed.poll_frame(cx)).await.unwrap_err(),
            Failure::Access
        );
        drop(feed);
        tokio::task::yield_now().await;
        assert!(tx.is_closed() && abort.is_finished());
    }
}

#[test]
fn thread_feed_rejects_removed_grants_but_allows_the_original_grant_set() {
    let mut initial = device();
    initial.scopes.insert(MobileScope::Prompt);
    assert_eq!(expiry(&device(), &initial, None), Ok(i64::MAX));
    assert_eq!(
        expiry(&initial, &device(), None),
        Err(Failure::Access),
        "feed kept stale prompt access"
    );
}
