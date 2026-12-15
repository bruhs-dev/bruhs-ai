//! Manual checks and routines use independent requests against the same cache.
use super::*;
use crate::mail::compose::test_support::CONNECTION_ID;
use std::time::Duration;

fn mail_host(server: &MockServer, mail: &ConnectedMail) -> AppsHost {
    host_at(
        server,
        SecretManager::new(SecretStore::in_memory()).with_connections(mail.connections.clone()),
        Some(mail.runtime.clone()),
    )
}

async fn gmail_profile(server: &MockServer, token: &str, account: &str, delay: u64) {
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/profile"))
        .and(header("authorization", format!("Bearer {token}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(delay))
                .set_body_json(json!({"emailAddress":account,"historyId":"100"})),
        )
        .mount(server)
        .await;
}

#[tokio::test]
async fn overlapping_mail_polls_share_a_page_but_keep_their_own_cursors() {
    let mail = ConnectedMail::gmail().await;
    let server = MockServer::start().await;
    let host = mail_host(&server, &mail);
    let mailbox = mail.mailbox.as_str();
    gmail_profile(&server, "synthetic-token", "you@example.test", 150).await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/threads"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"threads":[{"id":"fresh"}]})))
        .mount(&server)
        .await;
    serves_thread(
        &server,
        "fresh",
        vec![gmail_message(
            "m",
            "fresh",
            &["INBOX", "UNREAD"],
            1000,
            "New",
        )],
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"historyId":"100"})))
        .mount(&server)
        .await;
    let cursor = json!({"definition":digest("watch"), "after_ms": 500});
    let (baseline, watch, full) = tokio::join!(
        host.poll("mail", mailbox, &AppQuery::NewMail, None, "baseline", 1),
        host.poll(
            "mail",
            mailbox,
            &AppQuery::NewMail,
            Some(cursor.clone()),
            "watch",
            1
        ),
        host.poll(
            "mail",
            mailbox,
            &AppQuery::NewMail,
            Some(cursor.clone()),
            "watch",
            0
        ),
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
    assert_eq!(mail.session().await.revision().await.unwrap(), 1);
    let baseline = baseline.unwrap();
    assert!(baseline.events.is_empty());
    assert_eq!(baseline.cursor["after_ms"], 1000);
    let watch = watch.unwrap();
    assert_eq!(watch.status, None);
    assert_eq!(keys(&watch), [format!("mail:{mailbox}:fresh:1000")]);
    let full = full.unwrap();
    assert_eq!(full.status, None);
    assert!(full.events.is_empty());
    assert_eq!(full.cursor, cursor);
    let again = host
        .poll(
            "mail",
            mailbox,
            &AppQuery::NewMail,
            Some(watch.cursor),
            "watch",
            1,
        )
        .await
        .unwrap();
    assert!(again.events.is_empty());
    assert_eq!(again.status, None);
}

#[tokio::test]
async fn a_delayed_mail_poll_does_not_block_a_second_account() {
    let mail = ConnectedMail::gmail().await;
    let server = MockServer::start().await;
    let host = mail_host(&server, &mail);
    mail.connections
        .test_add_account(
            ServiceProvider::Gmail,
            "second-token",
            "second",
            "second-subject",
            "second@example.test",
        )
        .await;
    let other = mail
        .runtime
        .session(&mail.connections, ServiceProvider::Gmail, "second")
        .await
        .unwrap()
        .authorization()
        .mailbox()
        .clone();
    gmail_profile(&server, "synthetic-token", "you@example.test", 30_000).await;
    gmail_profile(&server, "second-token", "second@example.test", 0).await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/threads"))
        .and(header("authorization", "Bearer second-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"threads":[]})))
        .mount(&server)
        .await;
    let slow = host.poll(
        "mail",
        mail.mailbox.as_str(),
        &AppQuery::NewMail,
        None,
        "slow",
        1,
    );
    let fast = async {
        while server.received_requests().await.unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        host.poll("mail", other.as_str(), &AppQuery::NewMail, None, "fast", 1)
            .await
            .unwrap()
    };
    tokio::select! {
        _ = slow => panic!("the delayed account finished first"),
        result = tokio::time::timeout(Duration::from_secs(5), fast) => {
            assert_eq!(result.unwrap().status, None);
        }
    }
    assert_eq!(mail.session().await.revision().await.unwrap(), 0);
    assert!(mail.send_operations().is_empty());
}

#[tokio::test]
async fn cancelled_mail_refresh_leaves_waiters_free_to_resume_the_saved_page() {
    let mail = ConnectedMail::gmail().await;
    let server = MockServer::start().await;
    let host = mail_host(&server, &mail);
    let mailbox = mail.mailbox.as_str();
    let request = GmailSyncRequest {
        host_id: mail.runtime.host().as_str().into(),
        connection_id: CONNECTION_ID.into(),
        mailbox_id: Some(mailbox.into()),
        restart: false,
    };
    let refresh = || {
        mail.runtime
            .sync_page(&mail.connections, SyncClient::Gmail(&host.gmail), &request)
    };
    gmail_profile(&server, "synthetic-token", "you@example.test", 0).await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/threads"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"threads":[],"nextPageToken":"remaining"})),
        )
        .mount(&server)
        .await;
    let start = refresh().await.unwrap();
    assert!(!start.full_scan_complete);
    let draft = mail.mailbox.draft("keep", None).unwrap();
    let body = r#"{"body":"Private draft"}"#;
    mail.session()
        .await
        .save_draft(draft.clone(), 0, body.into())
        .await
        .unwrap();
    server.reset().await;
    for delay in [30_000, 400] {
        Mock::given(method("GET"))
            .and(path("/gmail/v1/users/me/threads"))
            .and(query_param("pageToken", "remaining"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(Duration::from_millis(delay))
                    .set_body_json(json!({"threads":[]})),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
    }
    let mut owner = Box::pin(refresh());
    tokio::select! {
        _ = &mut owner => panic!("delayed page completed early"),
        result = tokio::time::timeout(Duration::from_secs(3), async {
            while server.received_requests().await.unwrap().is_empty() {
                tokio::task::yield_now().await;
            }
        }) => result.unwrap(),
    }
    let mut waiting = Box::pin(refresh());
    assert!(futures_util::poll!(&mut waiting).is_pending());
    drop(owner);
    let (a, b, poll) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            waiting,
            refresh(),
            host.poll("mail", mailbox, &AppQuery::NewMail, None, "watch", 1)
        )
    })
    .await
    .unwrap();
    for page in [a, b] {
        let page = page.unwrap();
        assert!(page.full_scan_complete);
        assert_eq!(page.revision, start.revision + 1);
    }
    let poll = poll.unwrap();
    assert!(poll.events.is_empty());
    assert_eq!(poll.status, None);
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
    assert_eq!(
        mail.runtime.cached_draft(draft).await.unwrap(),
        Some((1, body.into()))
    );
    assert!(mail.send_operations().is_empty());
}

#[tokio::test]
async fn outlook_mail_poll_and_refresh_share_discovery_only_with_authorized_callers() {
    use crate::connections::Connections;

    let directory = bruhs_os::temp::tempdir().unwrap();
    let mail = MailRuntime::open(directory.path().join("mail.sqlite3"))
        .await
        .unwrap();
    let connections = Connections::test_connected(ServiceProvider::Outlook, "outlook-token").await;
    let mailbox = mail
        .session(&connections, ServiceProvider::Outlook, CONNECTION_ID)
        .await
        .unwrap()
        .authorization()
        .mailbox()
        .clone();
    let server = MockServer::start().await;
    let host = host_at(
        &server,
        SecretManager::new(SecretStore::in_memory()).with_connections(connections.clone()),
        Some(mail.clone()),
    );
    for (route, body) in [
        ("", json!({"id":"subject","mail":"you@example.test"})),
        ("/mailFolders/inbox", json!({"id":"inbox"})),
        ("/mailFolders/sentitems", json!({"id":"sent"})),
        (
            "/mailFolders",
            json!({"value":[{"id":"inbox","childFolderCount":0}]}),
        ),
    ] {
        let response = ResponseTemplate::new(200).set_body_json(body);
        let response = if route == "/mailFolders" {
            response.set_delay(Duration::from_millis(400))
        } else {
            response
        };
        Mock::given(method("GET"))
            .and(path(format!("/v1.0/me{route}")))
            .and(header("authorization", "Bearer outlook-token"))
            .respond_with(response)
            .mount(&server)
            .await;
    }
    let request = GmailSyncRequest {
        host_id: mail.host().as_str().into(),
        connection_id: CONNECTION_ID.into(),
        mailbox_id: None,
        restart: false,
    };
    let other = Connections::in_memory();
    let (first, poll, second, denied) = tokio::join!(
        mail.sync_page(&connections, SyncClient::Outlook(&host.outlook), &request),
        host.poll(
            "mail",
            mailbox.as_str(),
            &AppQuery::NewMail,
            None,
            "watch",
            1
        ),
        mail.sync_page(&connections, SyncClient::Outlook(&host.outlook), &request),
        mail.sync_page(&other, SyncClient::Outlook(&host.outlook), &request),
    );
    assert!(matches!(
        denied.unwrap_err().as_ref(),
        SyncError::Mail(MailError::Authorization(_))
    ));
    assert_eq!(first.unwrap().revision, 1);
    assert_eq!(second.unwrap().revision, 1);
    let poll = poll.unwrap();
    assert!(poll.events.is_empty());
    assert_eq!(poll.status, None);
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}
