use super::*;
mod attachments;
mod events_stream;
mod isolation;
mod sync_schedule;
use bruhs_mock_http::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::base64::URL_SAFE_NO_PAD;
use serde_json::{json, Value};

const TOKEN: &str = "synthetic-mail-api-token";

struct Fixture {
    _directory: bruhs_os::temp::TempDir,
    runtime: MailRuntime,
    client: crate::desktop_server_client::ServerClient,
    http: reqwest::Client,
    base: String,
    owner: (&'static str, String),
    provider: MockServer,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    async fn new() -> Self {
        Self::with_connections(
            bruhs_core::connections::Connections::test_connected(ServiceProvider::Gmail, TOKEN)
                .await,
        )
        .await
    }

    async fn with_connections(connections: bruhs_core::connections::Connections) -> Self {
        let directory = bruhs_os::temp::tempdir().unwrap();
        let runtime = MailRuntime::open(directory.path().join("mail.sqlite3"))
            .await
            .unwrap();
        let state = Arc::new(
            AppState::builder()
                .secret_store(bruhs_core::secrets::SecretStore::in_memory())
                .connections(connections)
                .build(),
        );
        state.attach_mail(runtime.clone()).unwrap();
        let provider = MockServer::builder().start().await;
        let config =
            crate::config::Config::from_settings(crate::config::Settings { port: Some("0") })
                .unwrap();
        let owner = config.access.owner_header();
        let app = crate::router(crate::config::ServerState {
            app: state,
            config: Arc::new(config),
            updates: bruhs_core::updates::UpdateChecker::new(bruhs_core::updates::BuildInfo::new(
                "", "", "unused",
            )),
        })
        .layer(Extension(Arc::new(
            GmailClient::for_test_origin(&provider.uri()).unwrap(),
        )));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client = crate::desktop_server_client::ServerClient::new(&base, &base).unwrap();
        Self {
            _directory: directory,
            runtime,
            client,
            http: bruhs_core::http_client::client(),
            base,
            owner,
            provider,
            server,
        }
    }

    fn request(&self) -> GmailSyncRequest {
        GmailSyncRequest {
            host_id: self.runtime.host().as_str().into(),
            connection_id: "synthetic-connection".into(),
            mailbox_id: None,
            restart: false,
        }
    }
}

async fn reply(fixture: &Fixture, route: &str, value: Value) {
    Mock::given(method("GET"))
        .and(path(format!("/gmail/v1/users/me/{route}")))
        .and(header("authorization", format!("Bearer {TOKEN}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(value))
        .mount(&fixture.provider)
        .await;
}

#[tokio::test]
async fn native_http_mail_sync_search_and_full_thread_use_the_real_router_cache_and_provider_transport(
) {
    let fixture = Fixture::new().await;
    assert!(fixture
        .client
        .mailboxes()
        .await
        .unwrap()
        .mailboxes
        .is_empty());
    let body = format!("{} full-history-needle", "PRIVATE-FULL-BODY ".repeat(3000));
    reply(
        &fixture,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"100"}),
    )
    .await;
    reply(&fixture, "threads", json!({"threads":[{"id":"thread-a"}]})).await;
    reply(&fixture,"threads/thread-a",json!({"id":"thread-a","messages":[{"id":"message-a","threadId":"thread-a","internalDate":"1794652800000","labelIds":["INBOX","UNREAD"],"payload":{"mimeType":"text/plain","headers":[{"name":"From","value":"Zoë <zoe@example.test>"},{"name":"To","value":"you@example.test"},{"name":"Subject","value":"HTTP mail fixture"}],"body":{"size":body.len(),"data":URL_SAFE_NO_PAD.encode(&body)}}}]})).await;
    let synced = fixture.client.sync_gmail(&fixture.request()).await.unwrap();
    assert!(synced.full_scan_complete);
    assert!(!synced.caught_up);
    let snapshot = fixture.client.mailboxes().await.unwrap();
    assert_eq!(snapshot.mailboxes.len(), 1);
    assert_eq!(snapshot.mailboxes[0].threads, 1);
    assert_eq!(snapshot.mailboxes[0].account_label, "you@example.test");
    let query = MailBrowseQuery {
        host_id: snapshot.host_id.clone(),
        query: "full-history-needle".into(),
        filter: bruhs_models::InboxFilter::All,
        page: 0,
        expected_revision: Some(synced.revision),
    };
    let page = fixture
        .client
        .browse_mailbox(&synced.mailbox_id, &query)
        .await
        .unwrap();
    assert_eq!(page.total_matches, 1);
    assert_eq!(page.rows[0].card.sender, "Zoë");
    assert!(serde_json::to_string(&page).unwrap().len() < 4000);
    let record = fixture
        .client
        .mail_thread(&snapshot.host_id, &synced.mailbox_id, "thread-a")
        .await
        .unwrap();
    assert_eq!(record.conversation.messages[0].body, body);
    assert_eq!(
        record.connected_mail.messages[0].envelope.to[0].address,
        "you@example.test"
    );
    let json = serde_json::to_string(&snapshot).unwrap();
    assert!(!json.contains(TOKEN));
    assert!(!json.contains("stable-subject"));
    let response = fixture
        .http
        .get(format!("{}/api/mail", fixture.base))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers().get("cache-control").unwrap(), "no-store");
    reply(&fixture, "history", json!({"historyId":"110"})).await;
    let mut request = fixture.request();
    request.mailbox_id = Some(synced.mailbox_id);
    assert!(fixture.client.sync_gmail(&request).await.unwrap().caught_up);
}

#[tokio::test]
async fn origin_host_generation_and_account_guards_run_before_provider_reads() {
    let fixture = Fixture::new().await;
    let request = fixture.request();
    let response = fixture
        .http
        .post(format!("{}/api/mail/gmail/sync", fixture.base))
        .header("origin", "https://untrusted.invalid")
        .json(&request)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let mut wrong_host = request.clone();
    wrong_host.host_id = "another-host".into();
    let response = fixture
        .http
        .post(format!("{}/api/mail/gmail/sync", fixture.base))
        .json(&wrong_host)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let mut wrong_generation = request.clone();
    wrong_generation.connection_id = "stale-connection".into();
    let response = fixture
        .http
        .post(format!("{}/api/mail/gmail/sync", fixture.base))
        .json(&wrong_generation)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let mut wrong_account = request;
    wrong_account.mailbox_id = Some("cached-mailbox-from-another-account".into());
    let response = fixture
        .http
        .post(format!("{}/api/mail/gmail/sync", fixture.base))
        .json(&wrong_account)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(fixture
        .provider
        .received_requests()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn provider_quota_is_a_redacted_http_429_with_its_retry_hint() {
    let fixture = Fixture::new().await;
    Mock::given(method("GET")).and(path("/gmail/v1/users/me/profile")).respond_with(ResponseTemplate::new(403).insert_header("Retry-After","120").set_body_json(json!({"error":{"errors":[{"reason":"userRateLimitExceeded","message":"PRIVATE-PROVIDER-DETAIL"}]}}))).mount(&fixture.provider).await;
    let response = fixture
        .http
        .post(format!("{}/api/mail/gmail/sync", fixture.base))
        .json(&fixture.request())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers().get("retry-after").unwrap(), "120");
    let body = response.text().await.unwrap();
    assert!(!body.contains(TOKEN));
    assert!(!body.contains("PRIVATE-PROVIDER-DETAIL"));
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["retry_after_seconds"],
        120
    );
    assert_eq!(
        fixture.client.mailboxes().await.unwrap().mailboxes[0].threads,
        0
    );
}

#[tokio::test]
async fn overlapping_gmail_refreshes_share_one_history_page() {
    let f = Fixture::new().await;
    reply(
        &f,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"100"}),
    )
    .await;
    reply(&f, "threads", json!({"threads":[]})).await;
    let initial = f.client.sync_gmail(&f.request()).await.unwrap();
    f.provider.reset().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(150))
                .set_body_json(json!({"historyId":"100"})),
        )
        .mount(&f.provider)
        .await;
    let request = f.request();
    let mut selected = request.clone();
    selected.mailbox_id = Some(initial.mailbox_id.clone());
    let (a, b, c) = tokio::join!(
        f.client.sync_gmail(&request),
        f.client.sync_gmail(&selected),
        f.client.sync_gmail(&selected)
    );
    assert_eq!(f.provider.received_requests().await.unwrap().len(), 1);
    for result in [a, b, c] {
        let page = result.unwrap();
        assert_eq!(page.mailbox_id, initial.mailbox_id);
        assert_eq!(page.revision, initial.revision + 1);
        assert!(page.caught_up);
    }
    // A subsequent refresh must check again, even for an unchanged history id.
    let next = f.client.sync_gmail(&selected).await.unwrap();
    assert_eq!(next.revision, initial.revision + 2);
    assert_eq!(f.provider.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn overlapping_quota_errors_preserve_retry_hints_and_allow_a_fresh_attempt() {
    let f = Fixture::new().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/profile"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_delay(std::time::Duration::from_millis(150))
                .insert_header("Retry-After", "60"),
        )
        .mount(&f.provider)
        .await;
    let refresh = |request: &GmailSyncRequest| {
        f.http
            .post(format!("{}/api/mail/gmail/sync", f.base))
            .json(request)
            .send()
    };
    let request = f.request();
    let mut wrong = f.request();
    wrong.mailbox_id = Some("someone-else".into());
    let (a, b, rejected) = tokio::join!(refresh(&request), refresh(&request), refresh(&wrong));
    assert_eq!(rejected.unwrap().status(), StatusCode::CONFLICT);
    for response in [a, b] {
        let response = response.unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()["retry-after"], "60");
    }
    assert_eq!(f.provider.received_requests().await.unwrap().len(), 1);
    assert_eq!(
        f.runtime.mailboxes().await.unwrap().mailboxes[0].revision,
        0
    );
    f.provider.reset().await;
    reply(
        &f,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"100"}),
    )
    .await;
    reply(&f, "threads", json!({"threads":[]})).await;
    assert_eq!(f.client.sync_gmail(&request).await.unwrap().revision, 1);
}

#[tokio::test]
async fn overlapping_explicit_restart_does_its_own_full_scan() {
    let f = Fixture::new().await;
    reply(
        &f,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"100"}),
    )
    .await;
    reply(&f, "threads", json!({"threads":[]})).await;
    let request = f.request();
    f.client.sync_gmail(&request).await.unwrap();
    f.provider.reset().await;
    Mock::given(method("GET"))
        .and(path("/gmail/v1/users/me/history"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(200))
                .set_body_json(json!({"historyId":"101"})),
        )
        .mount(&f.provider)
        .await;
    reply(
        &f,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"102"}),
    )
    .await;
    reply(&f, "threads", json!({"threads":[]})).await;
    let mut restart = request.clone();
    restart.restart = true;
    let (normal, fresh) = tokio::join!(f.client.sync_gmail(&request), async {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while f.provider.received_requests().await.unwrap().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        f.client.sync_gmail(&restart).await.unwrap()
    });
    let normal = normal.unwrap();
    assert!(normal.caught_up);
    assert_eq!(fresh.revision, normal.revision + 1);
    assert!(!fresh.caught_up);
    assert_eq!(f.provider.received_requests().await.unwrap().len(), 3);
}
