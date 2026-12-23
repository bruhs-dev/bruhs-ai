use super::{super::execute, InboxRequest, ServerClient, OFFLINE};
use bruhs_core::connections::Connections;
use bruhs_mock_http::{
    matchers::{method, path, query_param, query_param_is_missing},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{
    connections::ServiceProvider, mail::*, InboxConversation, InboxFilter, InboxMessage,
    InboxSource,
};

#[tokio::test]
async fn connected_inbox_reads_only_the_selected_server_mailbox_and_thread() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let local = Connections::in_memory();
    let snapshot = MailboxesSnapshot {
        host_id: "host-a".into(),
        mailboxes: vec![MailboxSummary {
            mailbox_id: "box-a".into(),
            provider: ServiceProvider::Outlook,
            last_connection_id: "old".into(),
            account_label: "you@example.test".into(),
            revision: 1,
            threads: 101,
            drafts: 0,
        }],
    };
    let mut conversation =
        InboxConversation::new(InboxSource::Email, "Native mail fixture", vec![], 1);
    conversation.receive(InboxMessage::incoming("Zoë", "Older saved body", 2));
    let thread = ConnectedMailThread {
        conversation,
        connected_mail: ConnectedMailMetadata {
            provider: ServiceProvider::Outlook,
            mailbox_id: "box-a".into(),
            external_thread_id: "external".into(),
            messages: vec![],
        },
    };
    let page = MailThreadsPage {
        host_id: snapshot.host_id.clone(),
        mailbox_id: "box-a".into(),
        revision: 2,
        page: 1,
        total_matches: 101,
        rows: vec![MailThreadRow {
            card: connected_mail_card(&thread.conversation, &thread.connected_mail),
            external_id: "external".into(),
        }],
    };
    Mock::given(method("GET"))
        .and(path("/api/mail"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&snapshot))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box-a/threads"))
        .and(query_param("host_id", "host-a"))
        .and(query_param("query", "Zoë & budget"))
        .and(query_param("filter", "unread"))
        .and(query_param("page", "1"))
        .and(query_param_is_missing("expected_revision"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&page))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box-a/threads/external"))
        .and(query_param("host_id", "host-a"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&thread))
        .expect(1)
        .mount(&server)
        .await;
    for route in ["/api/connections", "/api/mail/sync-schedule"] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
    }
    let data = execute(&local, Some(&client), InboxRequest::Mailboxes).await;
    assert_eq!(data.mailboxes.as_deref(), Some(&snapshot));
    let data = execute(
        &local,
        Some(&client),
        InboxRequest::Browse {
            host: snapshot.host_id.clone(),
            mailbox: "box-a".into(),
            query: "Zoë & budget".into(),
            filter: InboxFilter::Unread,
            page: 1,
        },
    )
    .await;
    assert_eq!(data.page.unwrap().rows, page.rows);
    let data = execute(
        &local,
        Some(&client),
        InboxRequest::Thread {
            host: snapshot.host_id,
            mailbox: page.mailbox_id,
            external: page.rows[0].external_id.clone(),
        },
    )
    .await;
    assert_eq!(data.thread.as_deref(), Some(&thread));
    assert_eq!(server.received_requests().await.unwrap().len(), 5);
}

#[tokio::test]
async fn connected_inbox_permission_error_is_private_and_never_falls_back_to_local_accounts() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let local = Connections::in_memory();
    Mock::given(method("GET"))
        .and(path("/api/mail"))
        .respond_with(ResponseTemplate::new(403).set_body_string("private server diagnostic"))
        .expect(1)
        .mount(&server)
        .await;
    let data = execute(&local, Some(&client), InboxRequest::Mailboxes).await;
    assert!(data.mailboxes.is_none() && data.mail.is_none());
    let error = data.error.unwrap();
    assert!(error.contains("access denied"));
    assert!(!error.contains("private"));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    assert_eq!(
        execute(&local, None, InboxRequest::Mailboxes)
            .await
            .error
            .as_deref(),
        Some(OFFLINE)
    );
}

#[tokio::test]
async fn connected_inbox_sync_resolves_the_current_outlook_connection_and_posts_one_page() {
    use bruhs_mock_http::matchers::body_json;
    use bruhs_models::connections::{ConnectionState, ServiceConnection};
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let local = Connections::in_memory();
    let provider = ServiceProvider::Outlook;
    let mailbox = Some("box-a".to_owned());
    let connection = ServiceConnection {
        id: Some("current".into()),
        provider,
        account: None,
        configured: true,
        scopes: vec![],
        state: ConnectionState::Connected,
        mailbox_id: mailbox.clone(),
    };
    Mock::given(method("GET"))
        .and(path("/api/connections/outlook"))
        .and(query_param("mailbox_id", "box-a"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&connection))
        .expect(1)
        .mount(&server)
        .await;
    let request = InboxRequest::ResolveMail {
        provider,
        mailbox: mailbox.clone(),
    };
    assert_eq!(
        execute(&local, Some(&client), request).await.mail,
        Some(vec![connection])
    );
    let expected = GmailSyncRequest {
        host_id: "host".into(),
        connection_id: "current".into(),
        mailbox_id: mailbox.clone(),
        restart: true,
    };
    Mock::given(method("POST"))
        .and(path("/api/mail/outlook/sync"))
        .and(body_json(expected))
        .respond_with(ResponseTemplate::new(200).set_body_json(MailSyncResult {
            host_id: "host".into(),
            mailbox_id: "box-a".into(),
            revision: 2,
            threads_updated: 8,
            full_scan_complete: false,
            caught_up: false,
        }))
        .expect(1)
        .mount(&server)
        .await;
    let request = InboxRequest::SyncSaved {
        host: "host".into(),
        provider,
        connection: "current".into(),
        mailbox,
        restart: true,
    };
    let page = execute(&local, Some(&client), request)
        .await
        .synced
        .unwrap();
    assert!(!page.caught_up);
    assert_eq!(page.threads_updated, 8);
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connected_inbox_automatic_checks_verify_host_and_never_replay_a_refusal() {
    use bruhs_mock_http::matchers::body_json;
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let provider = ServiceProvider::Gmail;
    let snapshot = MailboxesSnapshot {
        host_id: "host-a".into(),
        mailboxes: vec![MailboxSummary {
            mailbox_id: "box-a".into(),
            provider,
            last_connection_id: "old".into(),
            account_label: "you@example.test".into(),
            revision: 1,
            threads: 101,
            drafts: 0,
        }],
    };
    Mock::given(method("GET"))
        .and(path("/api/mail"))
        .respond_with(ResponseTemplate::new(200).set_body_json(snapshot))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/mailboxes/box-a/sync-schedule"))
        .and(body_json(MailSyncScheduleUpdate { automatic: false }))
        .respond_with(ResponseTemplate::new(403).set_body_string("secret diagnostic"))
        .expect(1)
        .mount(&server)
        .await;
    for host in ["other", "host-a"] {
        let request = InboxRequest::SetAutomatic {
            host: host.into(),
            provider,
            mailbox: "box-a".into(),
            automatic: false,
        };
        let data = execute(&Connections::in_memory(), Some(&client), request).await;
        assert!(!data.error.unwrap().contains("secret diagnostic"));
        assert!(data.schedules.is_empty());
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn connected_inbox_delete_requires_server_success_before_scoped_device_cleanup() {
    use bruhs_core::mail::device::{DeviceDraft, DeviceDraftScope, MailDeviceStore};
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("drafts.sqlite3");
    let scope = |mailbox: &str| DeviceDraftScope {
        origin: client.mail_compose_origin().into(),
        host_id: "host".into(),
        mailbox_id: mailbox.into(),
    };
    let store = MailDeviceStore::open(&file).await.unwrap();
    for mailbox in ["a", "b"] {
        let draft = DeviceDraft::new(
            scope(mailbox),
            ServiceProvider::Gmail,
            None,
            MailComposeContent {
                body: "private draft".into(),
                ..Default::default()
            },
        );
        store.save(draft, None, vec![]).await.unwrap();
    }
    drop(store);
    for (mailbox, code) in [("a", 409), ("b", 204)] {
        Mock::given(method("DELETE"))
            .and(path(format!("/api/mail/mailboxes/{mailbox}")))
            .and(query_param("host_id", "host"))
            .respond_with(ResponseTemplate::new(code))
            .expect(1)
            .mount(&server)
            .await;
        let result =
            super::remove(&client, "host".into(), mailbox.into(), Some(file.clone())).await;
        assert_eq!(result.removed, code == 204);
        assert_eq!(result.error.is_some(), code == 409);
    }
    let store = MailDeviceStore::open(&file).await.unwrap();
    assert_eq!(store.list(scope("a"), 0).await.unwrap().len(), 1);
    assert!(store.list(scope("b"), 0).await.unwrap().is_empty());
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connected_inbox_mid_sync_denial_requests_reconnection_without_retrying() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let local = Connections::in_memory();
    for (provider, route, code) in [
        (ServiceProvider::Gmail, "/api/mail/gmail/sync", 401),
        (ServiceProvider::Outlook, "/api/mail/outlook/sync", 403),
    ] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(code).set_body_string("private diagnostics"))
            .expect(1)
            .mount(&server)
            .await;
        let data = execute(
            &local,
            Some(&client),
            InboxRequest::SyncSaved {
                host: "host".into(),
                provider,
                connection: "connection".into(),
                mailbox: Some("box".into()),
                restart: false,
            },
        )
        .await;
        assert!(data.synced.is_none());
        let error = data.error.unwrap();
        assert!(
            error.starts_with("Reconnect"),
            "A disconnected sync gave no reconnect guidance"
        );
        assert!(!error.contains("private"));
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connected_inbox_live_reads_only_counts_and_distinguishes_missing_threads_from_permission_errors(
) {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let local = Connections::in_memory();
    let snapshot = MailboxesSnapshot {
        host_id: "host".into(),
        mailboxes: vec![],
    };
    Mock::given(method("GET"))
        .and(path("/api/mail"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&snapshot))
        .expect(1)
        .mount(&server)
        .await;
    let data = execute(&local, Some(&client), InboxRequest::MailCounts).await;
    assert_eq!(data.mailboxes.as_deref(), Some(&snapshot));
    for (id, code) in [("gone", 404), ("private", 403)] {
        Mock::given(method("GET"))
            .and(path(format!("/api/mail/mailboxes/box/threads/{id}")))
            .respond_with(ResponseTemplate::new(code))
            .expect(1)
            .mount(&server)
            .await;
        let data = execute(
            &local,
            Some(&client),
            InboxRequest::Thread {
                host: "host".into(),
                mailbox: "box".into(),
                external: id.into(),
            },
        )
        .await;
        assert_eq!(data.removed_thread, code == 404);
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}
