//! A rig for the scheduler tests: a fake Gmail and Outlook on loopback,
//! driven by a manual clock and power source. Provider requests are real HTTP
//! and take real time; the scheduler's waits only move when a test advances
//! the clock.

use super::{clock::ManualClock, MailScheduler, Power};
use crate::apps::{AppHttp, AppsHost};
use crate::connections::Connections;
use crate::mail::{
    gmail::GmailClient,
    outlook::OutlookClient,
    recovery_tests::{gmail_thread, graph_message},
    MailRuntime, SyncClient, SyncError,
};
use crate::secrets::{SecretManager, SecretStore};
use bruhs_mock_http::{matchers::any, Mock, MockServer, Request, ResponseTemplate};
use bruhs_models::{
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailSyncResult, MailSyncSchedule},
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex, PoisonError,
    },
    time::Duration,
};

const GMAIL: &str = "/gmail/v1/users/me";
const FOLDERS: &str = "/v1.0/me/mailFolders";
const DELTA: &str = "/v1.0/me/mailFolders/folder-inbox/messages/delta";
/// Folders per listing page, as Graph pages them by default.
const FOLDER_PAGE: usize = 10;

pub(super) fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Fails a test that hangs instead of letting it run forever.
pub(super) async fn bounded<F: Future>(seconds: u64, test: F) -> F::Output {
    tokio::time::timeout(secs(seconds), test)
        .await
        .expect("the test finished in time")
}

#[derive(Default)]
pub(super) struct FakePower(pub(super) AtomicBool);

impl Power for FakePower {
    fn on_battery(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// What one account's provider answers. Tests change it between steps.
#[derive(Clone)]
pub(super) struct Script {
    pub(super) email: String,
    /// Pages in the account's full scan (Gmail).
    pub(super) scan_pages: usize,
    /// Threads the next history or delta page reports as changed.
    pub(super) changed: Vec<String>,
    /// Answer history, delta and scan pages with 429 and this `Retry-After`.
    pub(super) throttle: Option<u64>,
    /// Answer history, delta and scan pages with 401.
    pub(super) sign_in: bool,
    /// Answer history, delta and scan pages with 500 and this body.
    pub(super) fail_body: Option<String>,
    /// How long history, delta and scan pages take.
    pub(super) delay: Duration,
    /// Mail folders in the account (Outlook). Changes arrive in the Inbox,
    /// whose id sorts after every other folder's; discovery moves it first.
    pub(super) folders: usize,
}

impl Script {
    pub(super) fn new(email: &str) -> Self {
        Self {
            email: email.into(),
            scan_pages: 1,
            changed: Vec::new(),
            throttle: None,
            sign_in: false,
            fail_body: None,
            delay: Duration::ZERO,
            folders: 1,
        }
    }
}

/// One fake for both providers, keyed by each account's bearer token.
struct Fake {
    origin: String,
    accounts: Mutex<HashMap<String, Script>>,
    clock: Arc<ManualClock>,
    /// Each request's bearer token and the clock time it arrived.
    arrivals: Mutex<Vec<(String, Duration)>>,
}

impl Fake {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let token = request
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .unwrap_or_default();
        self.arrivals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((token.to_owned(), self.clock.elapsed()));
        let Some(script) = self
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(token)
            .cloned()
        else {
            return ResponseTemplate::new(401);
        };
        let path = request.url.path();
        let query: HashMap<String, String> = request.url.query_pairs().into_owned().collect();
        match path.strip_prefix(GMAIL) {
            Some(route) => gmail(route, &query, &script),
            None => self.graph(path, &query, &script),
        }
    }

    fn graph(
        &self,
        path: &str,
        query: &HashMap<String, String>,
        script: &Script,
    ) -> ResponseTemplate {
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        if let Some(folder) = path
            .strip_prefix(FOLDERS)
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|rest| rest.strip_suffix("/messages/delta"))
            .filter(|folder| (0..script.folders).any(|n| folder_id(n) == *folder))
        {
            let anchored = format!(
                "{}{FOLDERS}/{folder}/messages/delta?$deltatoken=anchored",
                self.origin
            );
            if !query.contains_key("$deltatoken") {
                return ok(json!({"value":[],"@odata.deltaLink":anchored}));
            }
            let inbox = path == DELTA;
            return page(script, || {
                let changed: Vec<Value> = script
                    .changed
                    .iter()
                    .filter(|_| inbox)
                    .map(|id| json!({"id":format!("{id}-message"),"conversationId":id}))
                    .collect();
                json!({"value":changed,"@odata.deltaLink":anchored})
            });
        }
        match path {
            "/v1.0/me" => {
                ok(json!({"id":"subject","mail":script.email,"userPrincipalName":script.email}))
            }
            "/v1.0/me/mailFolders/inbox" => ok(json!({"id":"folder-inbox"})),
            "/v1.0/me/mailFolders/sentitems" => ok(json!({"id":"folder-sent"})),
            FOLDERS => {
                let skip = query
                    .get("$skip")
                    .and_then(|skip| skip.parse::<usize>().ok())
                    .unwrap_or(0);
                let end = script.folders.min(skip + FOLDER_PAGE);
                let value: Vec<Value> = (skip..end)
                    .map(|n| json!({"id":folder_id(n),"childFolderCount":0}))
                    .collect();
                let mut body = json!({ "value": value });
                if end < script.folders {
                    body["@odata.nextLink"] =
                        json!(format!("{}{FOLDERS}?$skip={end}", self.origin));
                }
                ok(body)
            }
            "/v1.0/me/messages" => match query.get("$filter") {
                Some(filter) => {
                    let id = filter.split('\'').nth(1).unwrap_or_default();
                    ok(json!({"value":[graph_message(id)]}))
                }
                None => ok(json!({"value":[{"id":"old-message","conversationId":"old"}]})),
            },
            _ => ResponseTemplate::new(404),
        }
    }
}

/// Folder `n` of an account; folder 0 is the Inbox.
fn folder_id(n: usize) -> String {
    if n == 0 {
        "folder-inbox".into()
    } else {
        format!("folder-{n:03}")
    }
}

/// A history or delta page: the script's failure, else `body`, after its delay.
fn page(script: &Script, body: impl FnOnce() -> Value) -> ResponseTemplate {
    let response = if script.sign_in {
        ResponseTemplate::new(401)
    } else if let Some(body) = &script.fail_body {
        ResponseTemplate::new(500).set_body_string(body.as_str())
    } else if let Some(seconds) = script.throttle {
        ResponseTemplate::new(429)
            .insert_header("retry-after", seconds.to_string().as_str())
            .set_body_json(json!({}))
    } else {
        ResponseTemplate::new(200).set_body_json(body())
    };
    response.set_delay(script.delay)
}

fn gmail(route: &str, query: &HashMap<String, String>, script: &Script) -> ResponseTemplate {
    let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
    match route {
        "/profile" => ok(json!({"emailAddress":script.email,"historyId":"100"})),
        "/history" => page(script, || {
            let history: Vec<Value> = script
                .changed
                .iter()
                .map(|id| json!({"messagesAdded":[{"message":{"threadId":id}}]}))
                .collect();
            json!({"historyId":"100","history":history})
        }),
        "/threads" => {
            let number = query
                .get("pageToken")
                .and_then(|token| token.strip_prefix('p'))
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(1);
            page(script, || {
                let mut body = json!({"threads":[{"id":format!("t{number}")}]});
                if number < script.scan_pages {
                    body["nextPageToken"] = json!(format!("p{}", number + 1));
                }
                body
            })
        }
        thread => match thread.strip_prefix("/threads/") {
            Some(id) => ok(gmail_thread(id)),
            None => ResponseTemplate::new(404),
        },
    }
}

pub(super) struct Account {
    pub(super) provider: ServiceProvider,
    pub(super) id: String,
    pub(super) token: String,
    pub(super) mailbox: String,
}

/// Every request the fake has seen, by account.
pub(super) struct Hits(pub(super) Vec<Request>);

impl Hits {
    fn of<'a>(&'a self, token: &'a str) -> impl Iterator<Item = &'a Request> + 'a {
        let bearer = format!("Bearer {token}");
        self.0.iter().filter(move |request| {
            request
                .headers
                .get("authorization")
                .is_some_and(|value| value.as_bytes() == bearer.as_bytes())
        })
    }

    pub(super) fn all(&self, token: &str) -> usize {
        self.of(token).count()
    }

    /// History or delta pages: one per steady check.
    pub(super) fn checks(&self, token: &str) -> usize {
        self.of(token)
            .filter(|request| {
                let path = request.url.path();
                path == format!("{GMAIL}/history")
                    || (path == DELTA
                        && request
                            .url
                            .query_pairs()
                            .any(|(key, _)| key == "$deltatoken"))
            })
            .count()
    }

    /// Gmail full-scan pages.
    pub(super) fn scan_pages(&self, token: &str) -> usize {
        self.of(token)
            .filter(|request| request.url.path() == format!("{GMAIL}/threads"))
            .count()
    }
}

pub(super) struct Rig {
    _folder: bruhs_os::temp::TempDir,
    pub(super) runtime: MailRuntime,
    pub(super) connections: Connections,
    pub(super) server: MockServer,
    fake: Arc<Fake>,
    pub(super) clock: Arc<ManualClock>,
    pub(super) power: Arc<FakePower>,
    gmail: Arc<GmailClient>,
    outlook: Arc<OutlookClient>,
    pub(super) accounts: Vec<Account>,
    pub(super) scheduler: Option<MailScheduler>,
}

impl Rig {
    /// One connected account of `provider`, never synced.
    pub(super) async fn new(provider: ServiceProvider) -> Self {
        let folder = bruhs_os::temp::tempdir().unwrap();
        let runtime = MailRuntime::open(folder.path().join("mail.sqlite3"))
            .await
            .unwrap();
        let connections = Connections::test_connected(provider, "token-0").await;
        let server = MockServer::start().await;
        let clock = Arc::new(ManualClock::new());
        let fake = Arc::new(Fake {
            origin: server.uri(),
            accounts: Mutex::default(),
            clock: clock.clone(),
            arrivals: Mutex::default(),
        });
        let responder = fake.clone();
        Mock::given(any())
            .respond_with(move |request: &Request| responder.respond(request))
            .mount(&server)
            .await;
        let mut rig = Self {
            gmail: Arc::new(GmailClient::for_test_origin(&server.uri()).unwrap()),
            outlook: Arc::new(OutlookClient::for_test_origin(&server.uri()).unwrap()),
            _folder: folder,
            runtime,
            connections,
            server,
            fake,
            clock,
            power: Arc::default(),
            accounts: Vec::new(),
            scheduler: None,
        };
        rig.script_for("token-0", Script::new("you@example.test"));
        rig.accounts.push(Account {
            provider,
            id: "synthetic-connection".into(),
            token: "token-0".into(),
            mailbox: rig.mailbox_of(provider, "synthetic-connection").await,
        });
        rig
    }

    /// A further Gmail account, never synced.
    pub(super) async fn add_gmail(&mut self) -> usize {
        let n = self.accounts.len();
        let (token, id, email) = (
            format!("token-{n}"),
            format!("connection-{n}"),
            format!("user{n}@example.test"),
        );
        self.connections
            .test_add_account(
                ServiceProvider::Gmail,
                &token,
                &id,
                &format!("subject-{n}"),
                &email,
            )
            .await;
        self.script_for(&token, Script::new(&email));
        let mailbox = self.mailbox_of(ServiceProvider::Gmail, &id).await;
        self.accounts.push(Account {
            provider: ServiceProvider::Gmail,
            id,
            token,
            mailbox,
        });
        n
    }

    /// The broker's mailbox for a connection, read without touching the cache.
    async fn mailbox_of(&self, provider: ServiceProvider, id: &str) -> String {
        self.connections
            .list()
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.provider == provider && row.id.as_deref() == Some(id))
            .and_then(|row| row.mailbox_id)
            .expect("a connected mailbox")
    }

    pub(super) fn script_for(&self, token: &str, script: Script) {
        self.fake
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token.into(), script);
    }

    pub(super) fn script(&self, account: usize, change: impl FnOnce(&mut Script)) {
        let mut accounts = self
            .fake
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        change(accounts.get_mut(&self.accounts[account].token).unwrap());
    }

    /// The clock time of every request the account's provider has seen.
    pub(super) fn arrivals(&self, account: usize) -> Vec<Duration> {
        let token = self.token(account);
        self.fake
            .arrivals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(seen, _)| seen == token)
            .map(|(_, at)| *at)
            .collect()
    }

    pub(super) fn token(&self, account: usize) -> &str {
        &self.accounts[account].token
    }

    pub(super) fn mailbox(&self, account: usize) -> &str {
        &self.accounts[account].mailbox
    }

    pub(super) fn client(&self, provider: ServiceProvider) -> SyncClient<'_> {
        match provider {
            ServiceProvider::Gmail => SyncClient::Gmail(&self.gmail),
            _ => SyncClient::Outlook(&self.outlook),
        }
    }

    /// One manual page, as an Inbox refresh asks for it.
    pub(super) async fn sync(&self, account: usize) -> Result<MailSyncResult, Arc<SyncError>> {
        let account = &self.accounts[account];
        let request = GmailSyncRequest {
            host_id: self.runtime.host().as_str().into(),
            connection_id: account.id.clone(),
            mailbox_id: Some(account.mailbox.clone()),
            restart: false,
        };
        self.runtime
            .sync_page(&self.connections, self.client(account.provider), &request)
            .await
    }

    /// Finishes the account's first scan by hand, as a manual sync would.
    pub(super) async fn seed(&self, account: usize) {
        let mut folders = 0;
        self.script(account, |script| folders = script.folders);
        // Discovery, an anchor and a delta page per folder, and a full scan.
        for _ in 0..12 + 3 * folders {
            if self.sync(account).await.unwrap().caught_up {
                return;
            }
        }
        panic!("the seed scan never caught up");
    }

    /// An App mail source on the same runtime, connections and provider.
    pub(super) fn apps(&self) -> AppsHost {
        AppsHost::new(
            SecretManager::new(SecretStore::in_memory()).with_connections(self.connections.clone()),
            AppHttp::with_upstream(*self.server.address()).unwrap(),
            Some(self.runtime.clone()),
            self.gmail.clone(),
            self.outlook.clone(),
        )
    }

    pub(super) async fn start(&mut self) -> MailScheduler {
        let scheduler = MailScheduler::new(
            self.runtime.clone(),
            self.connections.clone(),
            self.gmail.clone(),
            self.outlook.clone(),
            self.clock.clone(),
            self.power.clone(),
        );
        // The runtime ends with the test, and the supervisor with it.
        drop(scheduler.clone().start());
        self.scheduler = Some(scheduler.clone());
        self.settle().await;
        scheduler
    }

    pub(super) async fn hits(&self) -> Hits {
        Hits(self.server.received_requests().await.unwrap())
    }

    pub(super) fn status(&self, account: usize) -> Option<MailSyncSchedule> {
        self.runtime
            .schedule_status()
            .into_iter()
            .find(|status| status.mailbox_id == self.mailbox(account))
    }

    pub(super) fn now_ms(&self) -> i64 {
        use super::Clock as _;
        let wall = self.clock.wall();
        i64::try_from(
            wall.duration_since(std::time::SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    }

    /// Waits until every task and the supervisor sleep on the manual clock:
    /// nothing is in flight, and only advancing the clock makes progress.
    pub(super) async fn settle(&self) {
        let scheduler = self.scheduler.as_ref().expect("a started scheduler");
        let started = std::time::Instant::now();
        let (mut last, mut steady) = (None, 0);
        loop {
            tokio::time::sleep(Duration::from_millis(8)).await;
            let seen = self.clock.sleepers();
            let expected = scheduler.tasks() + 1;
            steady = if seen.0 == expected && last == Some(seen) {
                steady + 1
            } else {
                0
            };
            if steady >= 2 {
                return;
            }
            last = Some(seen);
            assert!(
                started.elapsed() < secs(20),
                "the scheduler never went idle: {seen:?} sleeping, {expected} expected"
            );
        }
    }

    /// Moves the clock to its next deadline and lets everything it woke finish.
    pub(super) async fn step(&self) {
        self.settle().await;
        let next = self.clock.next_deadline().expect("something sleeping");
        self.clock
            .advance(next.saturating_sub(self.clock.elapsed()));
        self.settle().await;
    }

    /// Runs the schedule for `span` of clock time, deadline by deadline.
    pub(super) async fn run_for(&self, span: Duration) {
        let end = self.clock.elapsed() + span;
        loop {
            self.settle().await;
            match self.clock.next_deadline() {
                Some(next) if next <= end => {
                    self.clock
                        .advance(next.saturating_sub(self.clock.elapsed()));
                }
                _ => break,
            }
        }
        self.clock.advance(end.saturating_sub(self.clock.elapsed()));
        self.settle().await;
    }

    /// Steps until `done` holds, at most `limit` of clock time.
    pub(super) async fn run_until(&self, limit: Duration, done: impl Fn(&Hits) -> bool) {
        let end = self.clock.elapsed() + limit;
        while !done(&self.hits().await) {
            assert!(
                self.clock.elapsed() < end,
                "nothing happened within {limit:?}"
            );
            self.step().await;
        }
    }
}

impl Rig {
    /// Waits in real time, without moving the clock, until a request lands.
    pub(super) async fn arrived(&self, what: &str, done: impl Fn(&Hits) -> bool) {
        let started = std::time::Instant::now();
        while !done(&self.hits().await) {
            assert!(started.elapsed() < secs(10), "{what} never arrived");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

/// Real-time polling for a condition that does not wait on the clock.
pub(super) async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let started = std::time::Instant::now();
    while !done() {
        assert!(started.elapsed() < secs(10), "{what} never happened");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
