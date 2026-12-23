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

fn status(state: MailDispatchState) -> MailSendStatus {
    MailSendStatus {
        host_id: "host".into(),
        mailbox_id: "box".into(),
        operation_id: "pending".into(),
        draft_id: "canonical".into(),
        draft_revision: 3,
        state,
        provider_message_id: None,
        provider_thread_id: None,
        problem: None,
    }
}

async fn pending(client: &ServerClient, store: &MailDeviceStore, state: MailDispatchState) -> i64 {
    let mut v =
        DeviceDraft::from_server(device(client), ServiceProvider::Gmail, remote(3)).unwrap();
    v.latest_send = Some(status(state));
    v.pending_send = Some(MailSendRequest {
        host_id: "host".into(),
        connection_id: "old".into(),
        operation_id: "pending".into(),
        revision: 3,
        digest: "reviewed".into(),
    });
    store.save(v, None, vec![]).await.unwrap().revision
}

fn recover(kind: mail::Recovery, local: i64) -> mail::Request {
    request(Operation::Recovery {
        client: "client".into(),
        local,
        operation: "pending".into(),
        kind,
    })
}

#[tokio::test]
async fn connected_inbox_shutdown_preserves_newer_edits_and_never_overwrites_a_pending_send() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("drafts.sqlite3");
    let store = MailDeviceStore::open(&path).await.unwrap();
    let initial =
        DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, remote(3)).unwrap();
    let mut old = store.save(initial, None, vec![]).await.unwrap();
    let snapshot = || mail::Checkpoint {
        scope: request(save()).scope,
        client: "client".into(),
        local: None,
        reply: remote(3).reply,
        content: MailComposeContent {
            body: "Final 🍊".into(),
            ..value()
        },
        writing: Some(value()),
    };
    closing::save_latest(&store, client.mail_compose_origin().into(), snapshot())
        .await
        .unwrap();
    old.value.content.body = "Stale callback".into();
    assert!(store
        .save(old.value, Some(old.revision), vec![])
        .await
        .is_err());
    drop(store);
    let store = MailDeviceStore::open(&path).await.unwrap();
    let current = store
        .load(device(&client), "client".into())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.value.content.body, "Final 🍊");
    assert!(current.value.dirty);
    assert_eq!(current.value.server_revision, 3);
    store.delete_scope(device(&client)).await.unwrap();
    pending(&client, &store, MailDispatchState::Queued).await;
    assert!(
        closing::save_latest(&store, client.mail_compose_origin().into(), snapshot())
            .await
            .is_err()
    );
    assert!(store
        .load(device(&client), "client".into())
        .await
        .unwrap()
        .unwrap()
        .value
        .pending_send
        .is_some());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn connected_inbox_cancel_is_only_for_the_corresponding_queued_operation() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = MailDeviceStore::open(dir.path().join("drafts.sqlite3"))
        .await
        .unwrap();
    let local = pending(&client, &store, MailDispatchState::Queued).await;
    let rejected = run(
        &client,
        store.clone(),
        recover(mail::Recovery::CheckSent, local),
    )
    .await;
    assert!(rejected.error.is_some());
    assert!(server.received_requests().await.unwrap().is_empty());
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/sends/pending/cancel"))
        .and(body_json(serde_json::json!({"host_id":"host"})))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(status(MailDispatchState::Cancelled)),
        )
        .expect(1)
        .mount(&server)
        .await;
    let cancel = recover(mail::Recovery::CancelSend, local);
    let result = run(&client, store.clone(), cancel.clone()).await;
    assert_eq!(result.error, None);
    let draft = result.compose.unwrap().draft.unwrap();
    assert!(!draft.pending && !draft.consumed);
    assert_eq!(draft.latest.unwrap().state, MailDispatchState::Cancelled);
    assert_eq!(
        run(&client, store, cancel).await.error.as_deref(),
        Some(CHANGED)
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn connected_inbox_explicit_check_sent_requires_fresh_account_and_exact_operation_evidence() {
    for outcome in ["other host", "other draft", "unconfirmed", "accepted"] {
        let server = MockServer::start().await;
        let client = ServerClient::new(server.uri(), server.uri()).unwrap();
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = MailDeviceStore::open(dir.path().join("drafts.sqlite3"))
            .await
            .unwrap();
        let local = pending(&client, &store, MailDispatchState::Uncertain).await;
        let restored = run(
            &client,
            store.clone(),
            request(Operation::Open("client".into())),
        )
        .await;
        assert!(restored.compose.unwrap().draft.unwrap().pending);
        assert!(server.received_requests().await.unwrap().is_empty());
        let host = if outcome == "other host" {
            "other"
        } else {
            "host"
        };
        Mock::given(method("GET"))
            .and(path("/api/mail"))
            .respond_with(ResponseTemplate::new(200).set_body_json(MailboxesSnapshot {
                host_id: host.into(),
                mailboxes: vec![MailboxSummary {
                    mailbox_id: "box".into(),
                    provider: ServiceProvider::Gmail,
                    last_connection_id: "stale".into(),
                    account_label: "me@example.test".into(),
                    revision: 3,
                    threads: 1,
                    drafts: 1,
                }],
            }))
            .expect(1)
            .mount(&server)
            .await;
        if outcome != "other host" {
            lookup(&server).await;
            let mut reply = status(if outcome == "unconfirmed" {
                MailDispatchState::Uncertain
            } else {
                MailDispatchState::Accepted
            });
            if outcome == "other draft" {
                reply.draft_id = "different".into();
            }
            Mock::given(method("POST"))
                .and(path("/api/mail/mailboxes/box/sends/pending/reconcile"))
                .and(body_json(MailSentReconcileRequest {
                    host_id: "host".into(),
                    connection_id: "current".into(),
                }))
                .respond_with(ResponseTemplate::new(200).set_body_json(reply))
                .expect(1)
                .mount(&server)
                .await;
        }
        let result = run(
            &client,
            store.clone(),
            recover(mail::Recovery::CheckSent, local),
        )
        .await;
        let record = store
            .load(device(&client), "client".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(record.value.pending_send.is_none(), outcome == "accepted");
        assert_eq!(record.value.consumed(), outcome == "accepted");
        assert_eq!(result.error.is_none(), outcome == "accepted");
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            if outcome == "other host" { 1 } else { 3 }
        );
    }
}

fn attachment(local: i64, content: MailComposeContent, change: mail::FileChange) -> mail::Request {
    request(Operation::Files {
        client: "client".into(),
        local: Some(local),
        reply: remote(2).reply,
        content,
        change,
    })
}

#[tokio::test]
async fn connected_inbox_attachment_persists_exact_bytes_before_upload_and_unlinks_before_delete() {
    use sha2::{Digest, Sha256};
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = MailDeviceStore::open(dir.path().join("drafts.sqlite3"))
        .await
        .unwrap();
    let initial =
        DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, remote(2)).unwrap();
    let local = store.save(initial, None, vec![]).await.unwrap().revision;
    let path_file = dir.path().join("sample.txt");
    let bytes = b"sample bytes";
    std::fs::write(&path_file, bytes).unwrap();
    let invalid = attachment(
        local,
        value(),
        mail::FileChange::Add(vec![dir.path().into()]),
    );
    assert!(run(&client, store.clone(), invalid).await.error.is_some());
    assert!(server.received_requests().await.unwrap().is_empty());
    let file = MailDraftFile {
        id: "server-file".into(),
        file_name: "sample.txt".into(),
        size_bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
    };
    let mut uploaded = remote(3);
    uploaded.content.attachments.push(file.id.clone());
    uploaded.uploads.push(file.clone());
    Mock::given(method("POST"))
        .and(|r: &bruhs_mock_http::Request| {
            r.url
                .path()
                .starts_with("/api/mail/mailboxes/box/drafts/client/files/")
        })
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&file))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/mail/mailboxes/box/drafts/client"))
        .and(body_json(MailDraftSave {
            host_id: "host".into(),
            expected_revision: 2,
            content: uploaded.content.clone(),
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(&uploaded))
        .expect(1)
        .mount(&server)
        .await;
    let save = attachment(
        local,
        value(),
        mail::FileChange::Add(vec![path_file.clone()]),
    );
    let result = run(&client, store.clone(), save).await;
    assert_eq!(result.error, None);
    let output = result.compose.unwrap();
    let id = output.files[0].id.clone();
    std::fs::remove_file(&path_file).unwrap();
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box/drafts/client"))
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&uploaded))
        .expect(1)
        .mount(&server)
        .await;
    let reopened = run(
        &client,
        store.clone(),
        request(Operation::Open("client".into())),
    )
    .await;
    assert_eq!(reopened.error, None);
    let output = reopened.compose.unwrap();
    assert_eq!(
        output.files[0].id, id,
        "Reopening replaced the local attachment ID"
    );
    assert_eq!(
        store
            .file(device(&client), "client".into(), id.clone())
            .await
            .unwrap(),
        bytes
    );
    let draft = output.draft.unwrap();
    assert!(!draft.dirty);
    let mut preview = review();
    preview.files.push(file);
    preview.content = uploaded.content;
    preview.revision = 4;
    lookup(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/mail/mailboxes/box/drafts/client/review"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&preview))
        .expect(1)
        .mount(&server)
        .await;
    let request = request(Operation::Review {
        client: "client".into(),
        local: draft.local.unwrap(),
    });
    let result = run(&client, store.clone(), request).await;
    assert_eq!(result.error, None);
    let output = result.compose.unwrap();
    assert_eq!(output.review.unwrap().files[0].file_name, "sample.txt");
    Mock::given(method("PUT"))
        .and(path("/api/mail/mailboxes/box/drafts/client"))
        .and(body_json(MailDraftSave {
            host_id: "host".into(),
            expected_revision: 4,
            content: value(),
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(remote(5)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(
            "/api/mail/mailboxes/box/drafts/client/files/server-file",
        ))
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(()))
        .expect(1)
        .mount(&server)
        .await;
    let remove = attachment(
        output.draft.unwrap().local.unwrap(),
        draft.content,
        mail::FileChange::Remove(id.clone()),
    );
    let result = run(&client, store.clone(), remove).await;
    assert_eq!(result.error, None);
    assert!(result.compose.unwrap().files.is_empty());
    assert!(store
        .file(device(&client), "client".into(), id)
        .await
        .is_err());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 7);
    assert_eq!(requests[5].method, "PUT");
    assert_eq!(requests[6].method, "DELETE");
}

#[tokio::test]
async fn connected_inbox_reopening_an_interrupted_send_reads_only_its_status_once() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let db = dir.path().join("pending.sqlite3");
    let mut v =
        DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, remote(3)).unwrap();
    v.pending_send = Some(MailSendRequest {
        host_id: "host".into(),
        connection_id: "old".into(),
        operation_id: "pending".into(),
        revision: 3,
        digest: "reviewed".into(),
    });
    let store = MailDeviceStore::open(&db).await.unwrap();
    store.save(v, None, vec![]).await.unwrap();
    drop(store);
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box/sends/pending"))
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(status(MailDispatchState::Accepted)))
        .mount(&server)
        .await;
    let store = MailDeviceStore::open(&db).await.unwrap();
    let result = run(
        &client,
        store.clone(),
        request(Operation::Open("client".into())),
    )
    .await;
    let draft = result.compose.unwrap().draft.unwrap();
    assert!(
        draft.consumed && !draft.pending,
        "Reopening an interrupted send did not resolve its saved operation"
    );
    assert_eq!(result.error, None);
    assert_eq!(draft.content, value());
    assert_eq!(draft.reply, remote(3).reply);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "GET");
    assert!(store.list(device(&client), 0).await.unwrap().is_empty());
    let saved = store
        .load(device(&client), "client".into())
        .await
        .unwrap()
        .unwrap();
    assert!(saved.value.pending_send.is_none());
    assert!(saved.value.consumed());
}

#[tokio::test]
async fn connected_inbox_status_refresh_rejects_a_different_draft_and_keeps_local_pending() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = MailDeviceStore::open(dir.path().join("guard.sqlite3"))
        .await
        .unwrap();
    let local = pending(&client, &store, MailDispatchState::Uncertain).await;
    let mut wrong = status(MailDispatchState::Accepted);
    wrong.draft_id = "other-draft".into();
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box/sends/pending"))
        .respond_with(ResponseTemplate::new(200).set_body_json(wrong))
        .mount(&server)
        .await;
    let result = run(
        &client,
        store.clone(),
        request(Operation::Status {
            client: "client".into(),
            local,
        }),
    )
    .await;
    assert!(
        result.error.is_some(),
        "Status from another draft cleared the interrupted operation"
    );
    let saved = store
        .load(device(&client), "client".into())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.revision, local);
    assert!(saved.value.pending_send.is_some());
    assert_eq!(
        saved.value.latest_send.unwrap().state,
        MailDispatchState::Uncertain
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn connected_inbox_interrupted_send_hides_the_old_receipt_and_retry_keeps_new_edits() {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = MailDeviceStore::open(dir.path().join("retry.sqlite3"))
        .await
        .unwrap();
    let mut v =
        DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, remote(3)).unwrap();
    let mut earlier = status(MailDispatchState::Rejected);
    earlier.operation_id = "previous".into();
    v.latest_send = Some(earlier);
    v.pending_send = Some(MailSendRequest {
        host_id: "host".into(),
        connection_id: "old".into(),
        operation_id: "pending".into(),
        revision: 3,
        digest: "reviewed".into(),
    });
    v.dirty = true;
    v.content.body = "New edits".into();
    let local = store.save(v, None, vec![]).await.unwrap().revision;
    let interrupted = run(
        &client,
        store.clone(),
        request(Operation::Open("client".into())),
    )
    .await;
    let draft = interrupted.compose.unwrap().draft.unwrap();
    assert!(
        draft.pending && draft.latest.is_none(),
        "An older send receipt was presented for an interrupted operation"
    );
    assert_eq!(interrupted.error.as_deref(), Some(UNCONFIRMED));
    assert_eq!(draft.local, Some(local));
    assert_eq!(draft.content.body, "New edits");
    Mock::given(method("GET"))
        .and(path("/api/mail/mailboxes/box/sends/pending"))
        .respond_with(ResponseTemplate::new(200).set_body_json(status(MailDispatchState::Accepted)))
        .mount(&server)
        .await;
    let retry = run(
        &client,
        store.clone(),
        request(Operation::Status {
            client: "client".into(),
            local,
        }),
    )
    .await;
    assert_eq!(retry.error, None);
    let restored = retry.compose.unwrap().draft.unwrap();
    assert!(restored.dirty && !restored.pending && !restored.consumed);
    assert_eq!(restored.content.body, "New edits");
    assert_eq!(restored.reply, remote(3).reply);
    assert_eq!(restored.latest.unwrap().state, MailDispatchState::Accepted);
    assert_eq!(store.list(device(&client), 0).await.unwrap().len(), 1);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests
        .iter()
        .all(|r| r.method == "GET" && r.url.path() == "/api/mail/mailboxes/box/sends/pending"));
}

#[tokio::test]
async fn connected_inbox_reopens_a_dispatching_operation_but_never_queries_another_host() {
    for same_host in [true, false] {
        let server = MockServer::start().await;
        let client = ServerClient::new(server.uri(), server.uri()).unwrap();
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = MailDeviceStore::open(dir.path().join("dispatch.sqlite3"))
            .await
            .unwrap();
        let revision = pending(&client, &store, MailDispatchState::Dispatching).await;
        if !same_host {
            let row = store
                .load(device(&client), "client".into())
                .await
                .unwrap()
                .unwrap();
            let mut value = row.value;
            value.pending_send.as_mut().unwrap().host_id = "other".into();
            store.save(value, Some(revision), vec![]).await.unwrap();
        }
        Mock::given(method("GET"))
            .and(path("/api/mail/mailboxes/box/sends/pending"))
            .and(query_param("host_id", "host"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(status(MailDispatchState::Queued)),
            )
            .mount(&server)
            .await;
        let result = run(
            &client,
            store.clone(),
            request(Operation::Open("client".into())),
        )
        .await;
        let draft = result.compose.unwrap().draft.unwrap();
        assert!(draft.pending && !draft.consumed);
        let received = server.received_requests().await.unwrap();
        if same_host {
            assert_eq!(received.len(), 1);
            assert_eq!(result.error, None);
            assert_eq!(draft.latest.unwrap().state, MailDispatchState::Queued);
            let reopened = run(&client, store, request(Operation::Open("client".into()))).await;
            assert!(reopened.compose.unwrap().draft.unwrap().pending);
            assert_eq!(server.received_requests().await.unwrap().len(), 1);
        } else {
            assert!(received.is_empty());
            assert!(draft.latest.is_none());
            assert_eq!(result.error.as_deref(), Some(CHANGED));
        }
    }
}

#[tokio::test]
async fn connected_inbox_file_states_follow_verified_uploads_across_partial_failure_and_restart() {
    use sha2::{Digest, Sha256};
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path_db = dir.path().join("files.sqlite3");
    let store = MailDeviceStore::open(&path_db).await.unwrap();
    let mut existing = remote(2);
    let first = MailDraftFile {
        id: "uploaded".into(),
        file_name: "notes.txt".into(),
        size_bytes: 1,
        sha256: format!("{:x}", Sha256::digest(b"a")),
    };
    existing.content.attachments.push(first.id.clone());
    existing.uploads.push(first);
    let initial =
        DeviceDraft::from_server(device(&client), ServiceProvider::Gmail, existing.clone())
            .unwrap();
    let local = store.save(initial, None, vec![]).await.unwrap().revision;
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, b"b").unwrap();
    let mut second = MailDraftFile {
        id: "second".into(),
        ..existing.uploads[0].clone()
    };
    Mock::given(method("POST"))
        .and(query_param("host_id", "host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&second))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    let added = run(
        &client,
        store.clone(),
        attachment(
            local,
            existing.content.clone(),
            mail::FileChange::Add(vec![file.clone()]),
        ),
    )
    .await;
    assert!(added.error.unwrap().contains("did not match"));
    let output = added.compose.unwrap();
    assert_eq!(output.files.len(), 2);
    assert!(output.files[0].uploaded && !output.files[1].uploaded);
    let id = output.files[1].id.clone();
    assert_ne!(output.files[0].id, id);
    drop(store);
    std::fs::remove_file(file).unwrap();
    let store = MailDeviceStore::open(&path_db).await.unwrap();
    let opened = run(
        &client,
        store.clone(),
        request(Operation::Open("client".into())),
    )
    .await;
    assert!(opened.error.is_none());
    let output = opened.compose.unwrap();
    assert!(output.files[0].uploaded && !output.files[1].uploaded);
    assert_eq!(output.files[1].id, id);
    let draft = output.draft.unwrap();
    assert!(draft.dirty);
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    second.sha256 = format!("{:x}", Sha256::digest(b"b"));
    Mock::given(method("POST"))
        .and(path(format!(
            "/api/mail/mailboxes/box/drafts/client/files/{id}"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(&second))
        .expect(1)
        .mount(&server)
        .await;
    existing.content.attachments.push(second.id.clone());
    existing.uploads.push(second);
    existing.revision = 3;
    Mock::given(method("PUT"))
        .and(path("/api/mail/mailboxes/box/drafts/client"))
        .respond_with(ResponseTemplate::new(200).set_body_json(existing))
        .expect(1)
        .mount(&server)
        .await;
    let saved = run(
        &client,
        store,
        request(Operation::Save {
            client: draft.client,
            local: draft.local,
            reply: draft.reply,
            content: draft.content,
        }),
    )
    .await;
    assert_eq!(saved.error, None);
    let output = saved.compose.unwrap();
    assert_eq!(output.files.len(), 2);
    assert!(output.files.iter().all(|file| file.uploaded));
    assert_eq!(output.files[1].id, id);
    assert!(!output.draft.unwrap().dirty);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].url.path(), requests[1].url.path());
}
