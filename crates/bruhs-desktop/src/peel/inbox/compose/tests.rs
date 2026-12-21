use super::*;
use bruhs_mock_http::{
    matchers::{body_json, method, path, query_param},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::connections::ServiceConnection;

fn request(operation: Operation) -> mail::Request {
    mail::Request {
        scope: mail::Scope {
            host: "host".into(),
            mailbox: "box".into(),
            provider: ServiceProvider::Gmail,
        },
        operation,
    }
}
fn value() -> MailComposeContent {
    MailComposeContent {
        to: "team@example.test".into(),
        subject: "Tomorrow".into(),
        body: "Ready".into(),
        ..Default::default()
    }
}
fn remote(revision: i64) -> MailComposeDraft {
    MailComposeDraft {
        host_id: "host".into(),
        mailbox_id: "box".into(),
        client_id: "client".into(),
        draft_id: "canonical".into(),
        revision,
        reply: Some(MailReplyTarget {
            external_thread_id: "provider-thread".into(),
            message_id: "selected-message".into(),
        }),
        content: if revision == 1 {
            MailComposeContent {
                body: String::new(),
                ..value()
            }
        } else {
            value()
        },
        uploads: vec![],
        latest_send: None,
    }
}
fn review() -> MailSendReview {
    MailSendReview {
        host_id: "host".into(),
        mailbox_id: "box".into(),
        client_id: "client".into(),
        draft_id: "canonical".into(),
        revision: 3,
        connection_id: "current".into(),
        digest: "approved".into(),
        from: MailAddress {
            name: "Me".into(),
            address: "me@example.test".into(),
        },
        recipients: value().validate_send().unwrap(),
        content: value(),
        files: vec![],
        message_id: "mail-id".into(),
        mime_size_bytes: 10,
        mime_sha256: "sha".into(),
    }
}
async fn lookup(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/connections/gmail"))
        .and(query_param("mailbox_id", "box"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ServiceConnection {
            id: Some("current".into()),
            provider: ServiceProvider::Gmail,
            mailbox_id: Some("box".into()),
            configured: true,
            account: None,
            state: ConnectionState::Connected,
            scopes: vec![],
        }))
        .expect(1)
        .mount(server)
        .await;
}
fn device(client: &ServerClient) -> DeviceDraftScope {
    DeviceDraftScope {
        origin: client.mail_compose_origin().into(),
        host_id: "host".into(),
        mailbox_id: "box".into(),
    }
}
fn save() -> Operation {
    Operation::Save {
        client: "client".into(),
        local: None,
        reply: remote(1).reply,
        content: value(),
    }
}
#[tokio::test]
async fn connected_inbox_saved_reply_uses_its_actual_revision_and_never_reposts_a_lost_send() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path_db = dir.path().join("test.sqlite3");
    let store = MailDeviceStore::open(&path_db).await.unwrap();
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/drafts"))
        .and(body_json(MailDraftCreate {
            host_id: "host".into(),
            client_id: "client".into(),
            reply: remote(1).reply,
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(remote(1)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/mailboxes/box/drafts/client"))
        .and(body_json(MailDraftSave {
            host_id: "host".into(),
            expected_revision: 1,
            content: value(),
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(remote(2)))
        .expect(1)
        .mount(&server)
        .await;
    let result = run(&client, store.clone(), request(save())).await;
    assert_eq!(
        result.error, None,
        "A new reply can have a prefilled subject and recipient"
    );
    let draft = result.compose.unwrap().draft.unwrap();
    assert_eq!(draft.revision, 2);
    assert!(!draft.dirty);
    lookup(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/drafts/client/review"))
        .and(body_json(MailReviewRequest {
            host_id: "host".into(),
            connection_id: "current".into(),
            expected_revision: 2,
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(review()))
        .expect(1)
        .mount(&server)
        .await;
    let result = run(
        &client,
        store.clone(),
        request(Operation::Review {
            client: "client".into(),
            local: draft.local.unwrap(),
        }),
    )
    .await;
    assert_eq!(result.error, None);
    let reply = result.compose.unwrap();
    let local = reply.draft.unwrap().local.unwrap();
    let reviewed = reply.review.unwrap();
    assert_eq!(reviewed.revision, 3);
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/drafts/client/send"))
        .respond_with(ResponseTemplate::new(502))
        .expect(1)
        .mount(&server)
        .await;
    let approve = request(Operation::Approve {
        client: reviewed.client_id,
        local,
        revision: reviewed.revision,
        draft: reviewed.draft_id,
        connection: reviewed.connection_id,
        digest: reviewed.digest,
    });
    let result = run(&client, store.clone(), approve.clone()).await;
    assert_eq!(result.error.as_deref(), Some(UNCONFIRMED));
    assert!(result.compose.unwrap().draft.unwrap().pending);
    let outgoing = server.received_requests().await.unwrap();
    assert_eq!(outgoing.len(), 6);
    let body: MailSendRequest = outgoing[4].body_json().unwrap();
    assert_eq!(body.digest, "approved");
    assert_eq!(body.host_id, "host");
    assert_eq!(body.revision, 3);
    assert_eq!(body.connection_id, "current");
    let endpoint = format!("/api/mail/mailboxes/box/sends/{}", body.operation_id);
    assert_eq!(outgoing[5].method, "GET");
    assert_eq!(outgoing[5].url.path(), endpoint);
    drop(store);
    let store = MailDeviceStore::open(&path_db).await.unwrap();
    let record = store
        .load(device(&client), "client".into())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        record.value.pending_send.unwrap().operation_id,
        body.operation_id
    );
    assert_eq!(
        run(&client, store.clone(), approve).await.error.as_deref(),
        Some(CHANGED)
    );
    Mock::given(method("GET"))
        .and(path(endpoint))
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(MailSendStatus {
            host_id: "host".into(),
            mailbox_id: "box".into(),
            operation_id: body.operation_id,
            draft_id: "canonical".into(),
            draft_revision: 3,
            state: MailDispatchState::Accepted,
            provider_message_id: None,
            provider_thread_id: None,
            problem: None,
        }))
        .expect(1)
        .mount(&server)
        .await;
    let result = run(
        &client,
        store.clone(),
        request(Operation::Status {
            client: "client".into(),
            local: record.revision,
        }),
    )
    .await;
    assert_eq!(result.error, None);
    let draft = result.compose.unwrap().draft.unwrap();
    assert!(!draft.pending && draft.consumed);
    assert!(store.list(device(&client), 0).await.unwrap().is_empty());
    assert_eq!(server.received_requests().await.unwrap().len(), 7);
}

#[tokio::test]
async fn connected_inbox_offline_device_draft_survives_reopening_and_isolated_mailboxes() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = MailDeviceStore::open(dir.path().join("test.sqlite3"))
        .await
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/drafts"))
        .respond_with(ResponseTemplate::new(403).set_body_string("private provider detail"))
        .expect(1)
        .mount(&server)
        .await;
    let saved = run(&client, store.clone(), request(save())).await;
    assert!(!saved.error.unwrap().contains("private provider"));
    assert!(saved.compose.unwrap().draft.unwrap().dirty);
    let list = run(
        &client,
        store.clone(),
        request(Operation::List {
            page: 0,
            revision: None,
        }),
    )
    .await;
    let rows = list.compose.unwrap().drafts.unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].subject, "Tomorrow");
    assert!(rows[0].device);
    let reopened = run(
        &client,
        store.clone(),
        request(Operation::Open("client".into())),
    )
    .await;
    assert_eq!(reopened.compose.unwrap().draft.unwrap().content, value());
    let other = DeviceDraftScope {
        mailbox_id: "other".into(),
        ..device(&client)
    };
    assert!(store.list(other, 0).await.unwrap().is_empty());
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connected_inbox_rejects_a_review_with_different_bcc_or_wrong_mailbox() {
    for foreign in [true, false] {
        let server = MockServer::start().await;
        let client = ServerClient::new(server.uri(), server.uri()).unwrap();
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = MailDeviceStore::open(dir.path().join("test.sqlite3"))
            .await
            .unwrap();
        let initial =
            DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, remote(2)).unwrap();
        let saved = store.save(initial, None, vec![]).await.unwrap();
        lookup(&server).await;
        let mut response = review();
        if foreign {
            response.mailbox_id = "other".into();
        } else {
            response.recipients.bcc.push(MailAddress {
                name: String::new(),
                address: "surprise@example.test".into(),
            });
        }
        Mock::given(method("POST"))
            .and(path("/api/mail/mailboxes/box/drafts/client/review"))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .expect(1)
            .mount(&server)
            .await;
        let result = run(
            &client,
            store,
            request(Operation::Review {
                client: "client".into(),
                local: saved.revision,
            }),
        )
        .await;
        assert_eq!(result.error.as_deref(), Some(CHANGED));
        assert!(result.compose.unwrap().review.is_none());
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }
}
