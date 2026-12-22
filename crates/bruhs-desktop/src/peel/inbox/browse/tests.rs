use super::{super::execute, *};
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
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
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
