use super::*;

#[tokio::test]
async fn holds_dedupes_expires_and_persists_offline_webhooks() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("relay.json");
    let mailbox = RelayMailbox::open(path.clone()).await.unwrap();

    // Refused while disabled
    let req = HoldWebhookRequest {
        task_id: "task-1".into(),
        delivery_key: "deliv-1".into(),
        uri: "/api/reactive/tasks/task-1/hook".into(),
        headers: BTreeMap::new(),
        query: BTreeMap::new(),
        body: r#"{"action":"opened"}"#.into(),
    };
    assert!(matches!(
        mailbox.hold_webhook(req.clone(), 1_000).await,
        Err(RelayMailboxError::Refused(_))
    ));

    // Enable holding with 2-hour window
    let cfg = RelayConfig {
        enabled: true,
        relay_url: "https://relay.bruhs.example".into(),
        environment_label: "Studio".into(),
        hold_webhooks_while_offline: true,
        max_hold_hours: 2,
        ..Default::default()
    };
    let snap = mailbox.update_config(cfg, 1_000).await.unwrap();
    assert!(snap.config.hold_webhooks_while_offline);

    // Enqueue and dedupe same delivery_key
    let first = mailbox.hold_webhook(req.clone(), 1_000).await.unwrap();
    let dup = mailbox.hold_webhook(req, 2_000).await.unwrap();
    assert_eq!(first.id, dup.id);

    // Enqueue a second webhook 1 hour later
    let req2 = HoldWebhookRequest {
        task_id: "task-1".into(),
        delivery_key: "deliv-2".into(),
        uri: "/api/reactive/tasks/task-1/hook".into(),
        headers: BTreeMap::new(),
        query: BTreeMap::new(),
        body: r#"{"action":"closed"}"#.into(),
    };
    mailbox.hold_webhook(req2, 3_600_000 + 1_000).await.unwrap();

    // Reopen from disk to prove persistence
    let reopened = RelayMailbox::open(path).await.unwrap();
    assert_eq!(
        reopened
            .snapshot(3_600_000 + 2_000)
            .await
            .held_webhook_count,
        2
    );

    // At 2.5 hours, first expired (> 2h) while second is still valid
    let (ready, expired) = reopened.drain_ready(9_000_000).await.unwrap();
    assert_eq!(expired, 1);
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].delivery_key, "deliv-2");
    assert_eq!(reopened.snapshot(9_000_000).await.held_webhook_count, 0);
}
