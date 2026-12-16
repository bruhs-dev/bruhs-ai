//! Recovery through `MailRuntime::sync_page`: dropped connections, a reopened
//! cache and expired provider state. A scripted loopback server stands in for
//! the provider because it can cut a response body short.

use super::{
    gmail::{GmailClient, GmailError},
    outlook::{OutlookClient, OutlookError},
    CacheError, CursorScope, MailError, MailRuntime, MailboxId, SendState, SyncClient, SyncError,
};
use crate::connections::Connections;
use bruhs_models::{
    base64::URL_SAFE_NO_PAD,
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailSyncResult},
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex, PoisonError,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

const CONNECTION: &str = "synthetic-connection";
const GMAIL: &str = "/gmail/v1/users/me";
const GRAPH: &str = "/v1.0/me";
const DELTA: &str = "/v1.0/me/mailFolders/folder-inbox/messages/delta";
const DRAFT: &str = r#"{"body":"Private draft"}"#;

enum Reply {
    Json(u16, Value),
    /// Promises 4 KiB, sends a few bytes and closes.
    Cut,
    /// 429 with `Retry-After: 7`.
    Throttled,
    /// Waits for `Server::release`, then answers like `Json`.
    Held(u16, Value),
}

/// What the scripted provider does next. Tests flip these between calls.
#[derive(Default)]
pub(super) struct Script {
    pub(super) no_changes: AtomicBool,
    cut_page: AtomicBool,
    cut_thread: AtomicBool,
    expired: AtomicBool,
    two_pages: AtomicBool,
    no_folders: AtomicBool,
    throttled: AtomicBool,
    held: AtomicBool,
}

struct Server {
    origin: String,
    seen: Arc<Mutex<Vec<String>>>,
    /// Signalled once a held reply has been requested.
    arrived: Arc<Notify>,
    release: Arc<Notify>,
}

impl Server {
    async fn start<H>(script: impl FnOnce(&str) -> H) -> Self
    where
        H: Fn(&str, &str) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let handler = Arc::new(script(&origin));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let (arrived, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (gate_in, gate_out) = (arrived.clone(), release.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (handler, log) = (handler.clone(), log.clone());
                let (arrived, release) = (gate_in.clone(), gate_out.clone());
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut chunk = [0; 1024];
                    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                        match stream.read(&mut chunk).await {
                            Ok(read) if read > 0 => head.extend_from_slice(&chunk[..read]),
                            _ => return,
                        }
                    }
                    let head = String::from_utf8_lossy(&head);
                    let target = head.split_whitespace().nth(1).unwrap_or("/");
                    let (path, query) = target.split_once('?').unwrap_or((target, ""));
                    let query = url::form_urlencoded::parse(query.as_bytes())
                        .map(|(key, value)| format!("{key}={value}"))
                        .collect::<Vec<_>>()
                        .join("&");
                    log.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(format!("{path}?{query}"));
                    let mut extra = "";
                    let (status, body, promised) = match handler(path, &query) {
                        Reply::Json(status, body) => {
                            let body = body.to_string();
                            let length = body.len();
                            (status, body, length)
                        }
                        Reply::Held(status, body) => {
                            arrived.notify_one();
                            release.notified().await;
                            let body = body.to_string();
                            let length = body.len();
                            (status, body, length)
                        }
                        Reply::Throttled => {
                            extra = "retry-after: 7\r\n";
                            (429, "{}".into(), 2)
                        }
                        Reply::Cut => (200, r#"{"value":[{"id":"#.into(), 4096),
                    };
                    let response = format!(
                        "HTTP/1.1 {status} Scripted\r\ncontent-type: application/json\r\n{extra}content-length: {promised}\r\nconnection: close\r\n\r\n{body}"
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            origin,
            seen,
            arrived,
            release,
        }
    }

    fn clear(&self) {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Requests to exactly `path` whose decoded query contains `needle`.
    /// Requests to a send or draft-send route, however the provider spells it.
    fn sends(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.iter()
            .filter(|line| {
                let route = line.split('?').next().unwrap_or_default().to_lowercase();
                route.ends_with("/send") || route.ends_with("/sendmail")
            })
            .cloned()
            .collect()
    }

    fn count(&self, path: &str, needle: &str) -> usize {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.iter()
            .filter(|line| {
                let (route, query) = line.split_once('?').unwrap_or((line, ""));
                route == path && query.contains(needle)
            })
            .count()
    }
}

pub(super) fn gmail_thread(id: &str) -> Value {
    let text = format!("Body of {id}");
    json!({"id": id, "messages": [{
        "id": format!("{id}-message"),
        "threadId": id,
        "internalDate": "1794652800000",
        "labelIds": ["INBOX", "UNREAD"],
        "payload": {
            "partId": "",
            "mimeType": "text/plain",
            "headers": [
                {"name": "From", "value": "Bo Lee <bo@example.test>"},
                {"name": "To", "value": "you@example.test"},
                {"name": "Subject", "value": format!("About {id}")},
                {"name": "Message-ID", "value": format!("<{id}@example.test>")},
                {"name": "Content-Type", "value": "text/plain; charset=utf-8"}
            ],
            "body": {"size": text.len(), "data": URL_SAFE_NO_PAD.encode(&text)}
        }
    }]})
}

pub(super) fn graph_message(thread: &str) -> Value {
    json!({"id":format!("{thread}-message"),"conversationId":thread,"parentFolderId":"folder-inbox","subject":"Café","body":{"contentType":"text","content":format!("Body of {thread}")},"from":{"emailAddress":{"name":null,"address":"sender@example.test"}},"sender":{"emailAddress":{"name":"Sender","address":"sender@example.test"}},"toRecipients":[{"emailAddress":{"name":"You","address":"you@example.test"}}],"ccRecipients":[],"bccRecipients":[],"replyTo":[],"internetMessageId":format!("<{thread}@example.test>"),"internetMessageHeaders":[],"receivedDateTime":"2026-11-14T00:00:00Z","sentDateTime":"2026-11-14T00:00:01Z","createdDateTime":"2026-11-14T00:00:00Z","isRead":false,"isDraft":false,"importance":"high","categories":[],"attachments":[]})
}

fn gmail_script(script: Arc<Script>) -> impl Fn(&str, &str) -> Reply {
    move |path, query| {
        let Some(route) = path
            .strip_prefix(GMAIL)
            .and_then(|route| route.strip_prefix('/'))
        else {
            return Reply::Json(404, json!({}));
        };
        match route {
            "profile" => Reply::Json(
                200,
                json!({"emailAddress":"you@example.test","historyId":"100"}),
            ),
            "history" if script.no_changes.load(SeqCst) => {
                Reply::Json(200, json!({"historyId":"120"}))
            }
            "history" if script.throttled.load(SeqCst) => Reply::Throttled,
            "history" if script.held.load(SeqCst) => Reply::Held(
                200,
                json!({"historyId":"110","history":[{"messagesAdded":[{"message":{"threadId":"new"}}]}]}),
            ),
            "history" if script.cut_page.load(SeqCst) => Reply::Cut,
            "history" if script.expired.load(SeqCst) => Reply::Json(404, json!({})),
            "history" => Reply::Json(
                200,
                json!({"historyId":"110","history":[{"messagesAdded":[{"message":{"threadId":"new"}}]}]}),
            ),
            "threads" if !script.two_pages.load(SeqCst) => {
                Reply::Json(200, json!({"threads":[{"id":"old"}]}))
            }
            "threads" if query.contains("pageToken=p2") => {
                Reply::Json(200, json!({"threads":[{"id":"second"}]}))
            }
            "threads" => Reply::Json(
                200,
                json!({"threads":[{"id":"first"}],"nextPageToken":"p2"}),
            ),
            thread => match thread.strip_prefix("threads/") {
                Some("new") if script.cut_thread.load(SeqCst) => Reply::Cut,
                Some(id) => Reply::Json(200, gmail_thread(id)),
                None => Reply::Json(404, json!({})),
            },
        }
    }
}

fn graph_script(script: Arc<Script>, origin: &str) -> impl Fn(&str, &str) -> Reply {
    let origin = origin.to_owned();
    let link = {
        let origin = origin.clone();
        move |path: &str, query: &str| format!("{origin}{path}?{query}")
    };
    move |path, query| match path {
        GRAPH => Reply::Json(
            200,
            json!({"id":"subject","mail":"you@example.test","userPrincipalName":"you@example.test"}),
        ),
        "/v1.0/me/mailFolders/inbox" => Reply::Json(200, json!({"id":"folder-inbox"})),
        "/v1.0/me/mailFolders/sentitems" => Reply::Json(200, json!({"id":"folder-sent"})),
        "/v1.0/me/mailFolders" if script.no_folders.load(SeqCst) => {
            Reply::Json(200, json!({"value":[]}))
        }
        "/v1.0/me/mailFolders" => Reply::Json(
            200,
            json!({"value":[{"id":"folder-inbox","childFolderCount":0}]}),
        ),
        DELTA if !query.contains("deltatoken=") => Reply::Json(
            200,
            json!({"value":[],"@odata.deltaLink":link(DELTA, "$deltatoken=anchored")}),
        ),
        DELTA if script.throttled.load(SeqCst) => Reply::Throttled,
        DELTA if script.held.load(SeqCst) => Reply::Held(
            200,
            json!({"value":[{"id":"new-message","conversationId":"new"}],"@odata.deltaLink":link(DELTA, "$deltatoken=next")}),
        ),
        DELTA if script.cut_page.load(SeqCst) => Reply::Cut,
        DELTA if script.expired.load(SeqCst) => {
            Reply::Json(410, json!({"error":{"code":"syncStateNotFound"}}))
        }
        DELTA => Reply::Json(
            200,
            json!({"value":[{"id":"new-message","conversationId":"new"}],"@odata.deltaLink":link(DELTA, "$deltatoken=next")}),
        ),
        "/v1.0/me/messages" if query.contains("$filter=") => {
            let id = query.split('\'').nth(1).unwrap_or_default();
            if id == "new" && script.cut_thread.load(SeqCst) {
                Reply::Cut
            } else {
                Reply::Json(200, json!({"value":[graph_message(id)]}))
            }
        }
        "/v1.0/me/messages" if !script.two_pages.load(SeqCst) => Reply::Json(
            200,
            json!({"value":[{"id":"old-message","conversationId":"old"}]}),
        ),
        "/v1.0/me/messages" if query.contains("$skiptoken=p2") => Reply::Json(
            200,
            json!({"value":[{"id":"second-message","conversationId":"second"}]}),
        ),
        "/v1.0/me/messages" => Reply::Json(
            200,
            json!({"value":[{"id":"first-message","conversationId":"first"}],"@odata.nextLink":format!("{origin}/v1.0/me/messages?$skiptoken=p2")}),
        ),
        _ => Reply::Json(404, json!({})),
    }
}

enum Client {
    Gmail(GmailClient),
    Outlook(OutlookClient),
}

/// What a failed or repeated page must leave exactly as it found it.
#[derive(Debug, PartialEq)]
struct Saved {
    revision: i64,
    cursor: Option<String>,
    threads: Vec<Option<String>>,
    draft: Option<(i64, String)>,
}

pub(super) struct Rig {
    pub(super) runtime: MailRuntime,
    pub(super) connections: Connections,
    pub(super) connection: &'static str,
    pub(super) mailbox: MailboxId,
    folder: bruhs_os::temp::TempDir,
    provider: ServiceProvider,
    server: Server,
    pub(super) script: Arc<Script>,
    client: Client,
}

impl Rig {
    pub(super) async fn new(provider: ServiceProvider) -> Self {
        let folder = bruhs_os::temp::tempdir().unwrap();
        let runtime = MailRuntime::open(folder.path().join("mail.sqlite3"))
            .await
            .unwrap();
        let connections = Connections::test_connected(provider, "synthetic-token").await;
        let mailbox = runtime
            .session(&connections, provider, CONNECTION)
            .await
            .unwrap()
            .authorization()
            .mailbox()
            .clone();
        let script = Arc::new(Script::default());
        let (server, client) = match provider {
            ServiceProvider::Gmail => {
                let server = Server::start(|_| gmail_script(script.clone())).await;
                let client = GmailClient::for_test_origin(&server.origin).unwrap();
                (server, Client::Gmail(client))
            }
            _ => {
                let server = Server::start(|origin| graph_script(script.clone(), origin)).await;
                let client = OutlookClient::for_test_origin(&server.origin).unwrap();
                (server, Client::Outlook(client))
            }
        };
        Self {
            runtime,
            connections,
            connection: CONNECTION,
            mailbox,
            folder,
            provider,
            server,
            script,
            client,
        }
    }

    /// Drops the only handle to the cache, then opens the same file again.
    async fn reopen(&mut self) {
        let spare = bruhs_os::temp::tempdir().unwrap();
        let placeholder = MailRuntime::open(spare.path().join("spare.sqlite3"))
            .await
            .unwrap();
        drop(std::mem::replace(&mut self.runtime, placeholder));
        self.runtime = MailRuntime::open(self.folder.path().join("mail.sqlite3"))
            .await
            .unwrap();
    }

    fn request(&self, restart: bool) -> GmailSyncRequest {
        GmailSyncRequest {
            host_id: self.runtime.host().as_str().into(),
            connection_id: self.connection.into(),
            mailbox_id: Some(self.mailbox.as_str().into()),
            restart,
        }
    }

    async fn run(&self, restart: bool) -> Result<MailSyncResult, Arc<SyncError>> {
        let client = match &self.client {
            Client::Gmail(client) => SyncClient::Gmail(client),
            Client::Outlook(client) => SyncClient::Outlook(client),
        };
        self.runtime
            .sync_page(&self.connections, client, &self.request(restart))
            .await
    }

    pub(super) async fn sync(&self) -> Result<MailSyncResult, Arc<SyncError>> {
        self.run(false).await
    }

    /// One saved thread "old" and a draft, with the cursor at its steady state.
    pub(super) async fn seed(&self) {
        self.script.no_folders.store(false, SeqCst);
        for _ in 0..12 {
            if self.sync().await.unwrap().full_scan_complete {
                break;
            }
        }
        let draft = self.mailbox.draft("keep", None).unwrap();
        self.runtime
            .session(&self.connections, self.provider, self.connection)
            .await
            .unwrap()
            .save_draft(draft, 0, DRAFT.into())
            .await
            .unwrap();
        self.server.clear();
    }

    async fn saved(&self, threads: &[&str]) -> Saved {
        let scope = match self.provider {
            ServiceProvider::Gmail => CursorScope::GmailHistory,
            _ => CursorScope::OutlookMailbox,
        };
        let mut saved = Vec::new();
        for id in threads {
            let reference = self.mailbox.thread(id).unwrap();
            saved.push(self.runtime.cached_thread(reference).await.unwrap());
        }
        Saved {
            revision: self
                .runtime
                .session(&self.connections, self.provider, self.connection)
                .await
                .unwrap()
                .revision()
                .await
                .unwrap(),
            cursor: self
                .runtime
                .cached_cursor(self.mailbox.clone(), scope)
                .await
                .unwrap(),
            threads: saved,
            draft: self
                .runtime
                .cached_draft(self.mailbox.draft("keep", None).unwrap())
                .await
                .unwrap(),
        }
    }

    /// Requests for the history or delta page.
    fn page_requests(&self) -> usize {
        match self.provider {
            ServiceProvider::Gmail => self.server.count(&format!("{GMAIL}/history"), ""),
            _ => self.server.count(DELTA, "deltatoken=anchored"),
        }
    }

    /// Requests for the full copy of thread "new".
    fn thread_requests(&self) -> usize {
        match self.provider {
            ServiceProvider::Gmail => self.server.count(&format!("{GMAIL}/threads/new"), ""),
            _ => self.server.count("/v1.0/me/messages", "eq 'new'"),
        }
    }

    fn is_network(&self, error: &SyncError) -> bool {
        matches!(
            error,
            SyncError::Gmail(GmailError::Network) | SyncError::Outlook(OutlookError::Network)
        )
    }
}

const PROVIDERS: [ServiceProvider; 2] = [ServiceProvider::Gmail, ServiceProvider::Outlook];

/// Cuts the page or the thread read, then checks nothing moved and the next
/// call commits the page exactly once.
async fn dropped(cut_thread: bool) {
    for provider in PROVIDERS {
        let rig = Rig::new(provider).await;
        rig.seed().await;
        let before = rig.saved(&["old", "new"]).await;
        assert!(before.threads[0].is_some() && before.threads[1].is_none());
        assert_eq!(before.draft, Some((1, DRAFT.into())));
        let cut = if cut_thread {
            &rig.script.cut_thread
        } else {
            &rig.script.cut_page
        };
        cut.store(true, SeqCst);
        let (a, b, c) = tokio::join!(rig.sync(), rig.sync(), rig.sync());
        for result in [a, b, c] {
            let error = result.unwrap_err();
            assert!(rig.is_network(&error), "{provider:?}: {error:?}");
        }
        assert_eq!(rig.page_requests(), 1, "{provider:?}");
        assert_eq!(
            rig.thread_requests(),
            usize::from(cut_thread),
            "{provider:?}"
        );
        assert_eq!(rig.saved(&["old", "new"]).await, before, "{provider:?}");
        cut.store(false, SeqCst);
        let page = rig.sync().await.unwrap();
        assert_eq!(page.revision, before.revision + 1, "{provider:?}");
        assert_eq!(rig.page_requests(), 2, "{provider:?}");
        assert_eq!(rig.thread_requests(), usize::from(cut_thread) + 1);
        let after = rig.saved(&["old", "new"]).await;
        assert_ne!(after.cursor, before.cursor, "{provider:?}");
        assert_eq!(after.threads[0], before.threads[0]);
        assert!(after.threads[1].is_some());
        assert_eq!(after.draft, before.draft);
    }
}

#[tokio::test]
async fn a_dropped_connection_mid_page_keeps_cursor_mail_and_drafts() {
    dropped(false).await;
}

#[tokio::test]
async fn a_dropped_connection_on_a_thread_fetch_does_not_advance_history() {
    dropped(true).await;
}

#[tokio::test]
async fn reopening_the_runtime_between_pages_continues_without_gaps_or_duplicates() {
    for provider in PROVIDERS {
        let mut rig = Rig::new(provider).await;
        rig.seed().await;
        rig.script.two_pages.store(true, SeqCst);
        rig.script.no_folders.store(true, SeqCst);
        // Gmail starts scanning at once; Outlook first rediscovers its folders.
        let restart = rig.run(true).await.unwrap();
        let first = if provider == ServiceProvider::Gmail {
            restart
        } else {
            assert!(!restart.full_scan_complete);
            rig.sync().await.unwrap()
        };
        assert!(
            !first.full_scan_complete && !first.caught_up,
            "{provider:?}"
        );
        assert_eq!(first.threads_updated, 1);
        assert!(rig.saved(&["old"]).await.threads[0].is_some());
        // Every handle to the first runtime goes away before the same file reopens.
        let host = rig.runtime.host().clone();
        rig.reopen().await;
        assert_eq!(rig.runtime.host(), &host);
        let second = rig.sync().await.unwrap();
        assert!(second.full_scan_complete, "{provider:?}");
        assert_eq!(second.revision, first.revision + 1);
        assert_eq!(second.threads_updated, 1);
        assert_eq!(second.caught_up, provider == ServiceProvider::Outlook);
        let saved = rig.saved(&["old", "first", "second"]).await;
        assert!(saved.threads[0].is_none(), "pruned only after page 2");
        assert!(saved.threads[1].is_some() && saved.threads[2].is_some());
        assert_eq!(saved.draft, Some((1, DRAFT.into())));
        let (first_path, second_path) = match provider {
            ServiceProvider::Gmail => (
                format!("{GMAIL}/threads/first"),
                format!("{GMAIL}/threads/second"),
            ),
            _ => ("/v1.0/me/messages".into(), "/v1.0/me/messages".into()),
        };
        let (first_needle, second_needle) = match provider {
            ServiceProvider::Gmail => ("", ""),
            _ => ("eq 'first'", "eq 'second'"),
        };
        assert_eq!(rig.server.count(&first_path, first_needle), 1);
        assert_eq!(rig.server.count(&second_path, second_needle), 1);
        if provider == ServiceProvider::Gmail {
            // Only a history page after the scan proves the mailbox is caught up.
            assert!(rig.sync().await.unwrap().caught_up);
        }
    }
}

#[tokio::test]
async fn overlapping_callers_share_one_recovery_scan_after_expired_state() {
    for provider in PROVIDERS {
        let rig = Rig::new(provider).await;
        rig.seed().await;
        let before = rig.saved(&["old"]).await;
        rig.script.expired.store(true, SeqCst);
        // Gmail's restart scan has a second page, so it cannot prune "old".
        rig.script.two_pages.store(true, SeqCst);
        let (a, b, c) = tokio::join!(rig.sync(), rig.sync(), rig.sync());
        let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
        assert_eq!(a.revision, before.revision + 1, "{provider:?}");
        assert_eq!((b.revision, c.revision), (a.revision, a.revision));
        assert_eq!(rig.page_requests(), 1, "{provider:?}");
        let restart: Vec<usize> = match provider {
            ServiceProvider::Gmail => [
                format!("{GMAIL}/profile"),
                format!("{GMAIL}/threads"),
                format!("{GMAIL}/threads/first"),
            ]
            .iter()
            .map(|path| rig.server.count(path, ""))
            .collect(),
            _ => [
                GRAPH,
                "/v1.0/me/mailFolders/inbox",
                "/v1.0/me/mailFolders/sentitems",
            ]
            .iter()
            .map(|path| rig.server.count(path, ""))
            .collect(),
        };
        assert_eq!(restart, [1, 1, 1], "{provider:?}");
        let after = rig.saved(&["old"]).await;
        assert_eq!(after.threads, before.threads);
        assert_eq!(after.draft, before.draft);
        let phase = serde_json::from_str::<Value>(&after.cursor.unwrap()).unwrap();
        let expected = if provider == ServiceProvider::Gmail {
            "full"
        } else {
            "discover"
        };
        assert_eq!(
            phase["phase"].as_str().or(phase["state"]["phase"].as_str()),
            Some(expected)
        );
    }
}

fn retry_hint(error: &SyncError) -> Option<u64> {
    match error {
        SyncError::Gmail(GmailError::RateLimited {
            retry_after_seconds,
        })
        | SyncError::Outlook(OutlookError::RateLimited {
            retry_after_seconds,
        }) => *retry_after_seconds,
        _ => None,
    }
}

#[tokio::test]
async fn outlook_throttling_gives_every_waiter_the_retry_hint() {
    for provider in PROVIDERS {
        let rig = Rig::new(provider).await;
        rig.seed().await;
        let before = rig.saved(&["old"]).await;
        rig.script.throttled.store(true, SeqCst);
        let (a, b, c) = tokio::join!(rig.sync(), rig.sync(), rig.sync());
        for result in [a, b, c] {
            let error = result.unwrap_err();
            assert_eq!(retry_hint(&error), Some(7), "{provider:?}: {error:?}");
        }
        assert_eq!(rig.page_requests(), 1, "{provider:?}");
        assert_eq!(rig.saved(&["old"]).await, before, "{provider:?}");
    }
}

#[tokio::test]
async fn a_page_started_before_reconnect_cannot_commit_after_it() {
    for provider in PROVIDERS {
        let mut rig = Rig::new(provider).await;
        rig.seed().await;
        let before = rig.saved(&["old", "new"]).await;
        rig.script.held.store(true, SeqCst);
        let reconnect = async {
            tokio::time::timeout(Duration::from_secs(10), rig.server.arrived.notified())
                .await
                .expect("the held page request never reached the provider");
            // A new connection generation for the same account takes the cache over.
            let renewed =
                Connections::test_connected_with_id(provider, "renewed-token", "renewed").await;
            rig.runtime
                .session(&renewed, provider, "renewed")
                .await
                .unwrap();
            rig.server.release.notify_one();
            renewed
        };
        let (delayed, renewed) = tokio::join!(rig.sync(), reconnect);
        let error = delayed.unwrap_err();
        assert!(
            matches!(
                &*error,
                SyncError::Mail(MailError::Cache(CacheError::AuthorizationChanged))
                    | SyncError::Gmail(GmailError::Mail(MailError::Cache(
                        CacheError::AuthorizationChanged
                    )))
                    | SyncError::Outlook(OutlookError::Mail(MailError::Cache(
                        CacheError::AuthorizationChanged
                    )))
                    | SyncError::Gmail(GmailError::SignIn)
                    | SyncError::Outlook(OutlookError::SignIn)
            ),
            "{provider:?}: {error:?}"
        );
        rig.connections = renewed;
        rig.connection = "renewed";
        // Rebinding the cache to the new generation is the only write: it
        // counts one revision, and the delayed page added nothing.
        let after = rig.saved(&["old", "new"]).await;
        assert_eq!(after.revision, before.revision + 1, "{provider:?}");
        assert_eq!(
            (&after.cursor, &after.threads, &after.draft),
            (&before.cursor, &before.threads, &before.draft),
            "{provider:?}"
        );
        rig.script.held.store(false, SeqCst);
        let page = rig.sync().await.unwrap();
        assert_eq!(page.revision, after.revision + 1, "{provider:?}");
        // The new generation starts its own scan rather than resuming the old cursor.
        let resumed = rig.saved(&["old"]).await.cursor.unwrap();
        assert!(resumed.contains("renewed"), "{provider:?}: {resumed}");
    }
}

#[tokio::test]
async fn sync_never_touches_queued_or_uncertain_sends() {
    for provider in PROVIDERS {
        let mut rig = Rig::new(provider).await;
        rig.seed().await;
        let session = rig
            .runtime
            .session(&rig.connections, provider, CONNECTION)
            .await
            .unwrap();
        let other = rig.mailbox.draft("other", None).unwrap();
        session
            .save_draft(other.clone(), 0, DRAFT.into())
            .await
            .unwrap();
        for (id, draft) in [
            ("op-queued", rig.mailbox.draft("keep", None).unwrap()),
            ("op-uncertain", other),
        ] {
            let review = session.review_send(draft, 1).await.unwrap();
            session.queue_send(id.into(), review).await.unwrap();
        }
        session.claim_send("op-uncertain".into()).await.unwrap();
        drop(session);
        // Reopening is what turns an interrupted dispatch into an uncertain one.
        rig.reopen().await;
        let states = |rig: &Rig| {
            let (host, mailbox) = (rig.runtime.host().clone(), rig.mailbox.clone());
            let runtime = rig.runtime.clone();
            async move {
                let mut states = Vec::new();
                for id in ["op-queued", "op-uncertain"] {
                    let (host, mailbox) = (host.clone(), mailbox.clone());
                    states.push(
                        runtime
                            .call(false, move |cache| {
                                Ok(cache.send_operation(id, &host, &mailbox)?)
                            })
                            .await
                            .unwrap()
                            .map(|operation| (operation.state, operation.receipt)),
                    );
                }
                states
            }
        };
        let before = states(&rig).await;
        assert_eq!(
            before
                .iter()
                .map(|s| s.as_ref().map(|s| s.0))
                .collect::<Vec<_>>(),
            [Some(SendState::Queued), Some(SendState::Uncertain)],
            "{provider:?}"
        );
        rig.server.clear();
        let saved = rig.saved(&["old"]).await;
        assert!(saved.draft.is_some(), "{provider:?}: no queued draft");
        rig.run(true).await.unwrap();
        for _ in 0..3 {
            rig.sync().await.unwrap();
        }
        assert!(rig.page_requests() > 0, "{provider:?}: no sync ran");
        assert_eq!(states(&rig).await, before, "{provider:?}");
        assert_eq!(rig.server.sends(), Vec::<String>::new(), "{provider:?}");
        // The restart and the syncs after it keep saved mail and the queued
        // send's draft exactly as they were.
        let after = rig.saved(&["old"]).await;
        assert_eq!(after.draft, saved.draft, "{provider:?}");
        assert!(after.threads[0].is_some(), "{provider:?}");
    }
}
