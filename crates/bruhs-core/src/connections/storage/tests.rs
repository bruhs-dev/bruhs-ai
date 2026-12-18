use super::*;

#[tokio::test]
async fn aborting_a_write_keeps_the_lease_until_blocking_io_finishes() {
    let started = Arc::new(tokio::sync::Notify::new());
    let mut store = Store::memory();
    store.before_write = Some(started.clone());
    let lease = store
        .lease(ServiceProvider::Google, Slot::Legacy)
        .await
        .unwrap();
    let memory = store.memory.clone().unwrap();
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let gate = std::thread::spawn(move || {
        let _blocked = memory.lock().unwrap();
        held_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    held_rx.recv().unwrap();
    let task = tokio::spawn(async move {
        let tokens = Tokens {
            id: "id".into(),
            access_token: "private".into(),
            refresh_token: None,
            expires_at_ms: None,
            account_id: "subject".into(),
            account: "user".into(),
            scopes: vec![],
            registration: "registration".into(),
        };
        lease.write(&tokens).await
    });
    started.notified().await;
    task.abort();
    let _ = task.await;
    assert!(tokio::time::timeout(
        std::time::Duration::from_millis(20),
        store.lease(ServiceProvider::Google, Slot::Legacy)
    )
    .await
    .is_err());
    release_tx.send(()).unwrap();
    gate.join().unwrap();
    let lease = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        store.lease(ServiceProvider::Google, Slot::Legacy),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(lease.read().await.unwrap().unwrap().access_token, "private");
    drop(lease);
}

#[tokio::test]
async fn a_failed_disconnect_tombstone_cannot_reveal_the_old_bundle() {
    let store = Store::memory();
    let provider = ServiceProvider::Google;
    let lease = store.lease(provider, Slot::Legacy).await.unwrap();
    let tokens = Tokens {
        id: "old".into(),
        access_token: "private".into(),
        refresh_token: None,
        expires_at_ms: None,
        account_id: "subject".into(),
        account: "user".into(),
        scopes: vec![],
        registration: "registration".into(),
    };
    lease.write(&tokens).await.unwrap();
    let memory = store.memory.as_ref().unwrap();
    {
        let mut memory = memory.lock().unwrap();
        let (metadata, _) = memory.get_mut(&(provider, Slot::Legacy)).unwrap();
        metadata.id = "disconnect-fence".into();
        metadata.state = ConnectionState::Unavailable;
        drop(memory);
    }
    assert!(lease.read().await.unwrap().is_none());
    drop(lease);
}
