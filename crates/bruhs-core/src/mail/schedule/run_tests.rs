//! The scheduler against a fake Gmail and Outlook on loopback, driven by a
//! manual clock and power source. Provider requests are real HTTP and take
//! real time; the scheduler's waits only move when a test advances the clock.

use super::{clock::ManualClock, MailScheduler, Power};
use crate::apps::{AppHttp, AppsHost};
use crate::connections::Connections;
use crate::mail::{
    gmail::GmailClient,
    outlook::OutlookClient,
    recovery_tests::{gmail_thread, graph_message},
    CursorScope, MailRuntime, SyncBatch, SyncClient, SyncError,
};
use crate::secrets::{SecretManager, SecretStore};
use bruhs_mock_http::{matchers::any, Mock, MockServer, Request, ResponseTemplate};
use bruhs_models::{
    apps::AppQuery,
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailCheckState, MailScanState, MailSyncResult, MailSyncSchedule},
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
const DELTA: &str = "/v1.0/me/mailFolders/folder-inbox/messages/delta";

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// Fails a test that hangs instead of letting it run forever.
async fn bounded<F: Future>(seconds: u64, test: F) -> F::Output {
    tokio::time::timeout(secs(seconds), test)
        .await
        .expect("the test finished in time")
}

#[derive(Default)]
struct FakePower(AtomicBool);

impl Power for FakePower {
    fn on_battery(&self) -> bool {
        self.0.load(SeqCst)
    }
}

/// What one account's provider answers. Tests change it between steps.
#[derive(Clone)]
struct Script {
    email: String,
    /// Pages in the account's full scan (Gmail).
    scan_pages: usize,
    /// Threads the next history or delta page reports as changed.
    changed: Vec<String>,
    /// Answer history, delta and scan pages with 429 and this `Retry-After`.
    throttle: Option<u64>,
    /// Answer history, delta and scan pages with 401.
    sign_in: bool,
    /// Answer history, delta and scan pages with 500 and this body.
    fail_body: Option<String>,
    /// How long history, delta and scan pages take.
    delay: Duration,
}

impl Script {
    fn new(email: &str) -> Self {
        Self {
            email: email.into(),
            scan_pages: 1,
            changed: Vec::new(),
            throttle: None,
            sign_in: false,
            fail_body: None,
            delay: Duration::ZERO,
        }
    }
}

/// One fake for both providers, keyed by each account's bearer token.
struct Fake {
    origin: String,
    accounts: Mutex<HashMap<String, Script>>,
}

impl Fake {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let token = request
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .unwrap_or_default();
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
        let anchored = format!("{}{DELTA}?$deltatoken=anchored", self.origin);
        match path {
            "/v1.0/me" => {
                ok(json!({"id":"subject","mail":script.email,"userPrincipalName":script.email}))
            }
            "/v1.0/me/mailFolders/inbox" => ok(json!({"id":"folder-inbox"})),
            "/v1.0/me/mailFolders/sentitems" => ok(json!({"id":"folder-sent"})),
            "/v1.0/me/mailFolders" => {
                ok(json!({"value":[{"id":"folder-inbox","childFolderCount":0}]}))
            }
            DELTA if !query.contains_key("$deltatoken") => {
                ok(json!({"value":[],"@odata.deltaLink":anchored}))
            }
            DELTA => page(script, || {
                let changed: Vec<Value> = script
                    .changed
                    .iter()
                    .map(|id| json!({"id":format!("{id}-message"),"conversationId":id}))
                    .collect();
                json!({"value":changed,"@odata.deltaLink":anchored})
            }),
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

struct Account {
    provider: ServiceProvider,
    id: String,
    token: String,
    mailbox: String,
}

/// Every request the fake has seen, by account.
struct Hits(Vec<Request>);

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

    fn all(&self, token: &str) -> usize {
        self.of(token).count()
    }

    /// History or delta pages: one per steady check.
    fn checks(&self, token: &str) -> usize {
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
    fn scan_pages(&self, token: &str) -> usize {
        self.of(token)
            .filter(|request| request.url.path() == format!("{GMAIL}/threads"))
            .count()
    }
}

struct Rig {
    _folder: bruhs_os::temp::TempDir,
    runtime: MailRuntime,
    connections: Connections,
    server: MockServer,
    fake: Arc<Fake>,
    clock: Arc<ManualClock>,
    power: Arc<FakePower>,
    gmail: Arc<GmailClient>,
    outlook: Arc<OutlookClient>,
    accounts: Vec<Account>,
    scheduler: Option<MailScheduler>,
}

impl Rig {
    /// One connected account of `provider`, never synced.
    async fn new(provider: ServiceProvider) -> Self {
        let folder = bruhs_os::temp::tempdir().unwrap();
        let runtime = MailRuntime::open(folder.path().join("mail.sqlite3"))
            .await
            .unwrap();
        let connections = Connections::test_connected(provider, "token-0").await;
        let server = MockServer::start().await;
        let fake = Arc::new(Fake {
            origin: server.uri(),
            accounts: Mutex::default(),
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
            clock: Arc::new(ManualClock::new()),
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
    async fn add_gmail(&mut self) -> usize {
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

    fn script_for(&self, token: &str, script: Script) {
        self.fake
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token.into(), script);
    }

    fn script(&self, account: usize, change: impl FnOnce(&mut Script)) {
        let mut accounts = self
            .fake
            .accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        change(accounts.get_mut(&self.accounts[account].token).unwrap());
    }

    fn token(&self, account: usize) -> &str {
        &self.accounts[account].token
    }

    fn mailbox(&self, account: usize) -> &str {
        &self.accounts[account].mailbox
    }

    fn client(&self, provider: ServiceProvider) -> SyncClient<'_> {
        match provider {
            ServiceProvider::Gmail => SyncClient::Gmail(&self.gmail),
            _ => SyncClient::Outlook(&self.outlook),
        }
    }

    /// One manual page, as an Inbox refresh asks for it.
    async fn sync(&self, account: usize) -> Result<MailSyncResult, Arc<SyncError>> {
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
    async fn seed(&self, account: usize) {
        for _ in 0..12 {
            if self.sync(account).await.unwrap().caught_up {
                return;
            }
        }
        panic!("the seed scan never caught up");
    }

    /// An App mail source on the same runtime, connections and provider.
    fn apps(&self) -> AppsHost {
        AppsHost::new(
            SecretManager::new(SecretStore::in_memory()).with_connections(self.connections.clone()),
            AppHttp::with_upstream(*self.server.address()).unwrap(),
            Some(self.runtime.clone()),
            self.gmail.clone(),
            self.outlook.clone(),
        )
    }

    async fn start(&mut self) -> MailScheduler {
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

    async fn hits(&self) -> Hits {
        Hits(self.server.received_requests().await.unwrap())
    }

    fn status(&self, account: usize) -> Option<MailSyncSchedule> {
        self.runtime
            .schedule_status()
            .into_iter()
            .find(|status| status.mailbox_id == self.mailbox(account))
    }

    fn now_ms(&self) -> i64 {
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
    async fn settle(&self) {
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
    async fn step(&self) {
        self.settle().await;
        let next = self.clock.next_deadline().expect("something sleeping");
        self.clock
            .advance(next.saturating_sub(self.clock.elapsed()));
        self.settle().await;
    }

    /// Runs the schedule for `span` of clock time, deadline by deadline.
    async fn run_for(&self, span: Duration) {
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
    async fn run_until(&self, limit: Duration, done: impl Fn(&Hits) -> bool) {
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
    async fn arrived(&self, what: &str, done: impl Fn(&Hits) -> bool) {
        let started = std::time::Instant::now();
        while !done(&self.hits().await) {
            assert!(started.elapsed() < secs(10), "{what} never arrived");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

/// Real-time polling for a condition that does not wait on the clock.
async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let started = std::time::Instant::now();
    while !done() {
        assert!(started.elapsed() < secs(10), "{what} never happened");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn checks_follow_the_active_and_background_tiers() {
    bounded(300, async {
        // (active, on battery, fewest and most checks in the next 10 min).
        let tiers = [
            (true, false, 8, 11),
            (true, true, 4, 5),
            (false, false, 1, 2),
            (false, true, 0, 0),
        ];
        for provider in [ServiceProvider::Gmail, ServiceProvider::Outlook] {
            for (active, on_battery, fewest, most) in tiers {
                let mut rig = Rig::new(provider).await;
                rig.seed(0).await;
                let seeded = rig.hits().await.checks(rig.token(0));
                rig.power.0.store(on_battery, SeqCst);
                if active {
                    rig.runtime.touch(rig.mailbox(0));
                }
                rig.start().await;
                // The first check starts within 30 s; an Outlook pass reaches
                // its delta page one 2 s pause later.
                rig.run_for(secs(32)).await;
                let first = rig.hits().await.checks(rig.token(0));
                assert_eq!(first, seeded + 1, "{provider:?} first check");
                rig.run_for(secs(600)).await;
                let checks = rig.hits().await.checks(rig.token(0)) - first;
                assert!(
                    (fewest..=most).contains(&checks),
                    "{provider:?} active={active} battery={on_battery}: {checks} checks"
                );
                // The window can end inside an Outlook pass's page pause.
                let status = rig.status(0).unwrap();
                assert!(
                    matches!(
                        status.state,
                        MailCheckState::Waiting | MailCheckState::Checking
                    ),
                    "{status:?}"
                );
                assert_eq!(
                    (status.active, status.scan, status.last_error),
                    (active, MailScanState::Complete, None)
                );
            }
        }
    })
    .await;
}

#[tokio::test]
async fn a_never_synced_mailbox_is_left_alone() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let scheduler = rig.start().await;
        rig.run_for(secs(1800)).await;
        rig.runtime.touch(rig.mailbox(0));
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(60)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), 0);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan, status.last_check_ms),
            (MailCheckState::Paused, MailScanState::NotStarted, None)
        );
        assert!(rig.runtime.mailboxes().await.unwrap().mailboxes.is_empty());
    })
    .await;
}

#[tokio::test]
async fn an_unfinished_scan_continues_on_ac_and_pauses_on_battery() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 6);
        rig.sync(0).await.unwrap();
        rig.power.0.store(true, SeqCst);
        rig.start().await;
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 1);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan),
            (MailCheckState::Paused, MailScanState::Scanning)
        );
        // On AC the scan resumes within one 30 s look, and pauses again
        // between pages once the machine is back on battery.
        rig.power.0.store(false, SeqCst);
        let token = rig.token(0).to_owned();
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 3)
            .await;
        rig.power.0.store(true, SeqCst);
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 3);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Paused);
        // While the mailbox is in use it continues on battery too.
        rig.runtime.touch(rig.mailbox(0));
        rig.run_until(secs(120), |hits| hits.checks(&token) >= 1)
            .await;
        assert_eq!(rig.hits().await.scan_pages(rig.token(0)), 6);
        let status = rig.status(0).unwrap();
        assert_eq!(status.scan, MailScanState::Complete);
        assert_eq!(status.last_error, None);
    })
    .await;
}

#[tokio::test]
async fn manual_only_stops_scheduled_checks_but_not_manual_refresh_or_routines() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 6);
        rig.sync(0).await.unwrap();
        rig.start().await;
        let token = rig.token(0).to_owned();
        // Mid-scan: the scheduler fetched page 2 and pauses before page 3.
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 2)
            .await;
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::ManualOnly);
        // Manual refresh and a routine poll still fetch.
        assert!(!rig.sync(0).await.unwrap().caught_up);
        assert_eq!(rig.hits().await.scan_pages(&token), 3);
        let poll = rig
            .apps()
            .poll("mail", rig.mailbox(0), &AppQuery::NewMail, None, "watch", 1)
            .await
            .unwrap();
        assert_eq!(poll.status, None);
        assert_eq!(rig.hits().await.scan_pages(&token), 4);
        rig.run_for(secs(600)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 4);
        // Turning it back on resumes without waiting a tier interval.
        rig.runtime
            .set_automatic(rig.mailbox(0), true)
            .await
            .unwrap();
        rig.run_until(secs(10), |hits| hits.scan_pages(&token) >= 5)
            .await;
    })
    .await;
}

#[tokio::test]
async fn a_scheduled_check_shares_one_page_with_a_manual_refresh_and_a_routine() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let seeded = rig.hits().await.checks(rig.token(0));
        rig.script(0, |script| {
            // Long enough for the other callers to join under load.
            script.delay = secs(3);
            script.changed = vec!["fresh".into()];
        });
        rig.start().await;
        let apps = rig.apps();
        // Every first check is due within 30 s.
        rig.clock.advance(secs(30));
        let token = rig.token(0).to_owned();
        let server = &rig.server;
        let arrived = async {
            loop {
                let hits = Hits(server.received_requests().await.unwrap());
                if hits.checks(&token) > seeded {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(secs(10), arrived).await.unwrap();
        let (manual, routine) = tokio::join!(
            rig.sync(0),
            apps.poll("mail", rig.mailbox(0), &AppQuery::NewMail, None, "watch", 1),
        );
        let manual = manual.unwrap();
        assert_eq!((manual.caught_up, manual.threads_updated), (true, 1));
        assert_eq!(routine.unwrap().status, None);
        rig.settle().await;
        let hits = rig.hits().await;
        assert_eq!(hits.checks(&token), seeded + 1);
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        assert!(status.last_check_ms.is_some());
        assert_eq!(status.last_error, None);
    })
    .await;
}

#[tokio::test]
async fn interactive_work_preempts_between_pages() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.start().await;
        let token = rig.token(0).to_owned();
        rig.run_until(secs(40), |hits| hits.scan_pages(&token) >= 2)
            .await;
        // A send or thread open takes the account lease during the pause.
        let access = rig
            .connections
            .access(ServiceProvider::Gmail, &rig.accounts[0].id)
            .await
            .unwrap();
        rig.run_for(secs(120)).await;
        assert_eq!(rig.hits().await.scan_pages(&token), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Waiting);
        drop(access);
        rig.run_until(secs(10), |hits| hits.scan_pages(&token) >= 3)
            .await;
    })
    .await;
}

#[tokio::test]
async fn reconnecting_mid_check_cancels_the_old_task_and_starts_fresh() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.start().await;
        rig.run_until(secs(40), |hits| hits.scan_pages("token-0") >= 2)
            .await;
        let before = rig.hits().await.all("token-0");
        rig.script_for("renewed-token", Script::new("you@example.test"));
        rig.connections
            .test_reconnect(
                ServiceProvider::Gmail,
                "synthetic-connection",
                "renewed",
                "renewed-token",
            )
            .await;
        // The new generation takes the cache over.
        rig.runtime
            .session(&rig.connections, ServiceProvider::Gmail, "renewed")
            .await
            .unwrap();
        rig.run_until(secs(120), |hits| hits.checks("renewed-token") >= 1)
            .await;
        let hits = rig.hits().await;
        assert_eq!(hits.all("token-0"), before, "the old generation kept going");
        assert!(hits.scan_pages("renewed-token") >= 1);
        let cursor = rig
            .runtime
            .saved_cursor(ServiceProvider::Gmail, rig.mailbox(0))
            .await
            .unwrap()
            .unwrap();
        assert!(cursor.contains("renewed"), "{cursor}");
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 1);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.last_error),
            (MailCheckState::Waiting, None)
        );
    })
    .await;
}

#[tokio::test]
async fn a_deleted_mailbox_stops_its_task_and_is_not_recreated() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.start().await;
        rig.run_for(secs(30)).await;
        let checked = rig.hits().await.all(rig.token(0));
        rig.runtime
            .delete_mailbox(rig.runtime.host().as_str().into(), rig.mailbox(0).into())
            .await
            .unwrap();
        rig.run_for(secs(900)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), checked);
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.scan),
            (MailCheckState::Paused, MailScanState::NotStarted)
        );
        // The account is disconnected: its task ends and its status goes.
        rig.connections
            .disconnect(ServiceProvider::Gmail, "synthetic-connection")
            .await
            .unwrap();
        rig.run_for(secs(61)).await;
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 0);
        assert_eq!(rig.status(0), None);
        rig.run_for(secs(900)).await;
        assert_eq!(rig.hits().await.all(rig.token(0)), checked);
        assert!(rig.runtime.mailboxes().await.unwrap().mailboxes.is_empty());
        assert!(rig.runtime.automatic(rig.mailbox(0)).await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn a_slow_account_never_delays_another() {
    bounded(60, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let fast = rig.add_gmail().await;
        rig.seed(0).await;
        rig.seed(fast).await;
        rig.script(0, |script| script.delay = secs(5));
        rig.start().await;
        let checked = rig.hits().await.checks(rig.token(fast));
        rig.clock.advance(secs(30));
        let started = std::time::Instant::now();
        eventually("the fast account's check", || {
            rig.status(fast).is_some_and(|status| {
                status.state == MailCheckState::Waiting && status.last_check_ms.is_some()
            })
        })
        .await;
        assert!(started.elapsed() < secs(4), "{:?}", started.elapsed());
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Checking);
        assert_eq!(rig.hits().await.checks(rig.token(fast)), checked + 1);
    })
    .await;
}

#[tokio::test]
async fn throttling_and_sign_in_errors_follow_the_pace_rules() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.script(0, |script| script.throttle = Some(600));
        let scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 2)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        let wait = status.next_check_ms.unwrap() - rig.now_ms();
        assert!(wait >= 600_000, "{wait}");
        assert_eq!(
            status.last_error.as_deref(),
            Some("Gmail is limiting requests. Saved mail is unchanged; wait and retry sync.")
        );
        // Neither asking nor waiting less than the retry delay checks.
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(590)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 2);
        rig.script(0, |script| {
            script.throttle = None;
            script.sign_in = true;
        });
        rig.run_until(secs(20), |hits| hits.checks("token-0") >= 3)
            .await;
        let requests = rig.hits().await.all("token-0");
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Stopped);
        assert_eq!(
            status.last_error.as_deref(),
            Some("Reconnect Gmail before syncing this mailbox.")
        );
        rig.run_for(secs(1800)).await;
        assert_eq!(rig.hits().await.all("token-0"), requests);
        assert_eq!(rig.scheduler.as_ref().unwrap().tasks(), 0);
        // A new connection generation starts a new task, which checks.
        rig.script_for("renewed-token", Script::new("you@example.test"));
        rig.connections
            .test_reconnect(
                ServiceProvider::Gmail,
                "synthetic-connection",
                "renewed",
                "renewed-token",
            )
            .await;
        rig.run_until(secs(120), |hits| hits.checks("renewed-token") >= 1)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!(
            (status.state, status.last_error),
            (MailCheckState::Waiting, None)
        );
    })
    .await;
}

#[tokio::test]
async fn schedule_errors_never_include_provider_bodies() {
    const SENTINEL: &str = "PROVIDER-BODY-SENTINEL-4471";
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.script(0, |script| {
            script.fail_body = Some(format!(
                "{{\"error\":{{\"message\":\"{SENTINEL} you@example.test\"}}}}"
            ));
        });
        let _scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 1)
            .await;
        rig.run_for(secs(60)).await;
        assert!(rig.hits().await.checks("token-0") >= 1);
        let error = rig.status(0).unwrap().last_error.unwrap();
        assert!(!error.is_empty());
        assert!(!error.contains(SENTINEL), "{error}");
        assert!(!error.contains("example.test"), "{error}");
        let shown = serde_json::to_string(&rig.runtime.schedule_status()).unwrap();
        assert!(!shown.contains(SENTINEL), "{shown}");
    })
    .await;
}

#[tokio::test]
async fn wake_triggers_one_immediate_check() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        rig.start().await;
        rig.run_for(secs(30)).await;
        let checked = rig.hits().await.checks(rig.token(0));
        // The lid was closed for two hours: only the wall clock moved.
        rig.clock.jump_wall(secs(7200));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), checked + 1);
        rig.run_for(secs(200)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), checked + 1);
    })
    .await;
}

#[tokio::test]
async fn new_mail_is_announced_only_when_threads_changed() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let mut announced = rig.runtime.subscribe_new_mail();
        let scheduler = rig.start().await;
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), 2);
        assert!(announced.try_recv().is_err());
        rig.script(0, |script| script.changed = vec!["fresh".into()]);
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks(rig.token(0)), 3);
        assert_eq!(announced.try_recv().unwrap(), rig.mailbox(0));
        assert!(announced.try_recv().is_err());
    })
    .await;
}

#[tokio::test]
async fn check_now_skips_the_tier_wait_but_not_the_rules() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        let never = rig.add_gmail().await;
        rig.seed(0).await;
        let scheduler = rig.start().await;
        rig.run_until(secs(30), |hits| hits.checks("token-0") >= 2)
            .await;
        let checked_at = rig.clock.elapsed();
        rig.clock.advance(secs(10));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 2);
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 3);
        assert_eq!(rig.clock.elapsed() - checked_at, secs(10));
        assert_eq!(rig.status(0).unwrap().last_check_ms, Some(rig.now_ms()));
        // A retry-delay floor holds.
        rig.script(0, |script| script.throttle = Some(120));
        scheduler.check_now(rig.mailbox(0));
        rig.settle().await;
        assert_eq!(rig.hits().await.checks("token-0"), 4);
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(60)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 4);
        // Manual-only holds once the floor has passed.
        rig.script(0, |script| script.throttle = None);
        rig.run_until(secs(300), |hits| hits.checks("token-0") >= 5)
            .await;
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.settle().await;
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.checks("token-0"), 5);
        // A mailbox that never finished a first scan is never started.
        scheduler.check_now(rig.mailbox(never));
        rig.run_for(secs(30)).await;
        assert_eq!(rig.hits().await.all(rig.token(never)), 0);
    })
    .await;
}

#[tokio::test]
async fn first_checks_are_staggered_between_5_and_30_seconds() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        for _ in 0..2 {
            rig.add_gmail().await;
        }
        for account in 0..3 {
            rig.seed(account).await;
        }
        let seeded: Vec<usize> = {
            let hits = rig.hits().await;
            (0..3)
                .map(|account| hits.checks(rig.token(account)))
                .collect()
        };
        rig.start().await;
        let mut first: Vec<Option<Duration>> = vec![None; 3];
        while rig.clock.elapsed() < secs(31) {
            rig.step().await;
            let hits = rig.hits().await;
            for (account, at) in first.iter_mut().enumerate() {
                if at.is_none() && hits.checks(rig.token(account)) > seeded[account] {
                    *at = Some(rig.clock.elapsed());
                }
            }
        }
        let mut first: Vec<Duration> = first.into_iter().map(Option::unwrap).collect();
        for at in &first {
            assert!(secs(5) <= *at && *at <= secs(30), "{first:?}");
        }
        first.sort();
        first.dedup();
        assert_eq!(first.len(), 3, "{first:?}");
    })
    .await;
}

#[tokio::test]
async fn an_invalid_checkpoint_stops_until_a_restart_writes_a_new_cursor() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let session = rig
            .runtime
            .session(&rig.connections, ServiceProvider::Gmail, "synthetic-connection")
            .await
            .unwrap();
        let (revision, _) = session
            .sync_checkpoint(CursorScope::GmailHistory)
            .await
            .unwrap();
        let broken = (CursorScope::GmailHistory, r#"{"phase":"broken"}"#.to_owned());
        session
            .apply_sync(
                revision,
                SyncBatch {
                    upserts: vec![],
                    confirmed_deleted: vec![],
                    cursor: Some(broken),
                },
            )
            .await
            .unwrap();
        drop(session);
        let requests = rig.hits().await.all("token-0");
        let scheduler = rig.start().await;
        rig.run_for(secs(30)).await;
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Stopped);
        assert_eq!(
            status.last_error.as_deref(),
            Some("The saved Gmail sync position is invalid. Restart sync; saved drafts are retained.")
        );
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(1800)).await;
        assert_eq!(rig.hits().await.all("token-0"), requests);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Stopped);
        // Only an explicit restart, by hand, recovers; checks then resume.
        let restart = GmailSyncRequest {
            host_id: rig.runtime.host().as_str().into(),
            connection_id: "synthetic-connection".into(),
            mailbox_id: Some(rig.mailbox(0).into()),
            restart: true,
        };
        rig.runtime
            .sync_page(&rig.connections, rig.client(ServiceProvider::Gmail), &restart)
            .await
            .unwrap();
        let checks = rig.hits().await.checks("token-0");
        rig.run_until(secs(10), |hits| hits.checks("token-0") > checks)
            .await;
        let status = rig.status(0).unwrap();
        assert_eq!((status.state, status.last_error), (MailCheckState::Waiting, None));
    })
    .await;
}

/// One hour, as a provider's `Retry-After`.
const HOUR: u64 = 3600;

#[tokio::test]
async fn a_retry_delay_survives_manual_only_set_during_the_throttled_page() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.seed(0).await;
        let seeded = rig.hits().await.checks("token-0");
        rig.script(0, |script| {
            script.throttle = Some(HOUR);
            script.delay = secs(1);
        });
        let scheduler = rig.start().await;
        rig.clock.advance(secs(30));
        rig.arrived("the throttled page", |hits| hits.checks("token-0") > seeded)
            .await;
        // Manual-only arrives while the 429 is in flight, then is undone.
        rig.runtime
            .set_automatic(rig.mailbox(0), false)
            .await
            .unwrap();
        rig.settle().await;
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::ManualOnly);
        rig.runtime
            .set_automatic(rig.mailbox(0), true)
            .await
            .unwrap();
        rig.settle().await;
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(HOUR - 10)).await;
        assert_eq!(rig.hits().await.checks("token-0"), seeded + 1);
        let status = rig.status(0).unwrap();
        assert_eq!(status.state, MailCheckState::Waiting);
        assert!(status.next_check_ms.unwrap() - rig.now_ms() >= 9_000);
        rig.script(0, |script| script.throttle = None);
        rig.run_for(secs(20)).await;
        assert_eq!(rig.hits().await.checks("token-0"), seeded + 2);
    })
    .await;
}

#[tokio::test]
async fn a_retry_delay_survives_a_first_scan_paused_on_battery_during_the_throttled_page() {
    bounded(120, async {
        let mut rig = Rig::new(ServiceProvider::Gmail).await;
        rig.script(0, |script| script.scan_pages = 4);
        rig.sync(0).await.unwrap();
        rig.script(0, |script| {
            script.throttle = Some(HOUR);
            script.delay = secs(1);
        });
        let scheduler = rig.start().await;
        rig.clock.advance(secs(30));
        rig.arrived("the throttled page", |hits| hits.scan_pages("token-0") > 1)
            .await;
        // On battery and not in use, the unfinished scan pauses; then AC returns.
        rig.power.0.store(true, SeqCst);
        rig.settle().await;
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Paused);
        rig.power.0.store(false, SeqCst);
        scheduler.check_now(rig.mailbox(0));
        rig.run_for(secs(HOUR - 10)).await;
        assert_eq!(rig.hits().await.scan_pages("token-0"), 2);
        assert_eq!(rig.status(0).unwrap().state, MailCheckState::Waiting);
        // The retried page is the only one before the next 2 s page pause.
        rig.script(0, |script| script.throttle = None);
        rig.run_for(secs(11)).await;
        assert_eq!(rig.hits().await.scan_pages("token-0"), 3);
    })
    .await;
}
