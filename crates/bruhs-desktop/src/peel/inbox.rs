use super::{
    open_browser,
    server_client::{ServerClient, SseMessage},
    Cancel,
};
use bruhs_core::connections::Connections;
use bruhs_models::{
    apps::{open_apps_from_own_address, AppsListing, MAILBOXES_UNAVAILABLE},
    connections::{AttemptState, ConnectionState},
    crew::{AppGrant, ServiceNotice},
    inbox_accounts::InboxProvider,
    vault::MAY_HAVE_CHANGED,
    CalendarSyncEvent, GoogleCalendarSyncState,
};
use bruhs_peel::chat::{CalendarUpdates, InboxData, InboxRequest, InboxService};
use std::{sync::Arc, time::Duration};
use tokio::{
    runtime::Handle,
    sync::{mpsc, Mutex},
};

#[path = "inbox/browse.rs"]
mod browse;
#[path = "inbox/compose.rs"]
mod compose;
#[path = "inbox/live.rs"]
mod live;

const CALENDAR_ERROR: &str = "Can't reach Google Calendar. Check the Bruhs server and refresh.";
const MAIL_ERROR: &str = "Can't read mail accounts. Check your keychain and refresh.";
const LOGIN_ERROR: &str = "Couldn’t sign in. Try connecting again.";
const OPEN_ERROR: &str = "Couldn’t open the sign-in page.";
const TIMEOUT: &str = "Sign-in timed out. Refresh to check your accounts.";
type Failure = &'static str;

pub(super) fn service(runtime: Handle, mail: Connections) -> InboxService {
    let server = Arc::new(std::sync::OnceLock::new());
    let requests = runtime.clone();
    let client = server.clone();
    let draft_store = Arc::new(compose::Store::default());
    let drafts = draft_store.clone();
    let closing = server.clone();
    let service = InboxService::new(move |request| {
        let drafts = drafts.clone();
        let mail = mail.clone();
        let client = client.clone();
        let task = requests.spawn(async move {
            let server = client.get_or_init(|| ServerClient::from_env().ok().map(Arc::new));
            if let InboxRequest::Compose(request) = request {
                drafts.execute(server.as_deref(), *request).await
            } else {
                execute(&mail, server.as_deref(), request).await
            }
        });
        let cancel = Cancel(task.abort_handle());
        async move {
            let _cancel = cancel;
            task.await.unwrap_or_else(|_| InboxData {
                error: Some("Account update interrupted. Refresh to try again.".into()),
                ..Default::default()
            })
        }
    })
    .with_draft_flush(move |checkpoint| {
        if let Some(Some(server)) = closing.get() {
            draft_store.flush(server.mail_compose_origin().into(), checkpoint);
        }
    });
    let service = live::listen(service, runtime.clone(), server.clone());
    let events = Arc::new(Mutex::new(None));
    service.with_events(move || {
        let events = events.clone();
        let runtime = runtime.clone();
        let server = server.clone();
        async move {
            let mut stream = events.lock().await;
            if stream.is_none() {
                let task = runtime.spawn(async move {
                    let client = server
                        .get_or_init(|| ServerClient::from_env().ok().map(Arc::new))
                        .clone()?;
                    Some(Stream::start(client))
                });
                *stream = task.await.ok()?;
            }
            stream.as_mut()?.next().await
        }
    })
}

struct Stream {
    rx: mpsc::Receiver<SseMessage<CalendarSyncEvent>>,
    _cancel: Cancel,
}

impl Stream {
    fn start(server: Arc<ServerClient>) -> Self {
        let (tx, rx) = mpsc::channel(128);
        let task = tokio::spawn(
            server.run_sse::<CalendarSyncEvent>("/api/calendar/events/stream".into(), tx),
        );
        Self {
            rx,
            _cancel: Cancel(task.abort_handle()),
        }
    }
    async fn next(&mut self) -> Option<CalendarUpdates> {
        loop {
            let mut messages = vec![];
            if self.rx.recv_many(&mut messages, 64).await == 0 {
                return None;
            }
            let mut unreadable = false;
            let events: Vec<_> = messages
                .into_iter()
                .filter_map(|message| match message {
                    SseMessage::Event(event) => Some(event),
                    SseMessage::Undecodable => {
                        unreadable = true;
                        None
                    }
                    SseMessage::Disconnected => None,
                })
                .collect();
            if unreadable || !events.is_empty() {
                return Some(CalendarUpdates { events, unreadable });
            }
        }
    }
}

async fn execute(
    mail: &Connections,
    server: Option<&ServerClient>,
    request: InboxRequest,
) -> InboxData {
    if matches!(
        request,
        InboxRequest::Mailboxes
            | InboxRequest::MailCounts
            | InboxRequest::Browse { .. }
            | InboxRequest::Thread { .. }
            | InboxRequest::ResolveMail { .. }
            | InboxRequest::SyncSaved { .. }
            | InboxRequest::SetAutomatic { .. }
            | InboxRequest::RemoveSaved { .. }
    ) {
        return browse::execute(server, request).await;
    }
    let mut data = InboxData::default();
    let grant = matches!(request, InboxRequest::SetMailboxAccess { .. });
    let read_access = matches!(
        request,
        InboxRequest::List | InboxRequest::Mail { .. } | InboxRequest::Disconnect { .. }
    );
    let result = mutate(mail, server, request, &mut data).await;
    if grant {
        return data;
    }
    let mut error = result.err();
    let accounts = async {
        let mut rows = Vec::new();
        for provider in InboxProvider::ALL {
            rows.extend(mail.accounts(provider.mail()).await.ok()?);
        }
        Some(rows)
    };
    let calendars = async {
        let server = server?;
        let (states, calendars) = tokio::join!(
            server.fetch_google_sync_state(),
            server.fetch_google_calendars()
        );
        Some((states.ok()?, calendars.ok()?))
    };
    (data.mail, data.google) = tokio::join!(accounts, calendars);
    if read_access
        && data
            .mail
            .iter()
            .flatten()
            .any(|m| m.state == ConnectionState::Connected && m.mailbox_id.is_some())
    {
        match read_apps(server).await {
            Ok(listing) => data.apps = Some(listing),
            Err(message) => data.access_error = Some(message),
        }
    }
    if data.mail.is_none() {
        error.get_or_insert(MAIL_ERROR);
    }
    if data.google.is_none() {
        error.get_or_insert(CALENDAR_ERROR);
    }
    data.error = error.map(str::to_owned);
    data
}

async fn read_apps(server: Option<&ServerClient>) -> Result<AppsListing, String> {
    let server = server.ok_or(MAILBOXES_UNAVAILABLE)?;
    server.apps_listing().await.map_err(|error| match error {
        super::server_client::ServerError::Status { code, .. }
            if code == reqwest::StatusCode::FORBIDDEN =>
        {
            open_apps_from_own_address(server.base_url())
        }
        _ if error.is_not_found() => ServiceNotice::ServingOld.message().into(),
        _ => error.vault_message(),
    })
}

async fn mutate(
    mail: &Connections,
    server: Option<&ServerClient>,
    request: InboxRequest,
    data: &mut InboxData,
) -> Result<(), Failure> {
    match request {
        InboxRequest::Compose(_)
        | InboxRequest::Mailboxes
        | InboxRequest::MailCounts
        | InboxRequest::Browse { .. }
        | InboxRequest::Thread { .. }
        | InboxRequest::ResolveMail { .. }
        | InboxRequest::SyncSaved { .. }
        | InboxRequest::SetAutomatic { .. }
        | InboxRequest::RemoveSaved { .. } => return Err("Expected an account operation."),
        InboxRequest::List | InboxRequest::ListCalendars => {}
        InboxRequest::SetMailboxAccess {
            mailbox_id,
            agent_id,
            granted,
        } => {
            let Some(client) = server else {
                data.access_error = Some(MAILBOXES_UNAVAILABLE.into());
                return Ok(());
            };
            let grant = AppGrant::Mailbox { mailbox_id };
            match client.set_app_grant(&agent_id, &grant, granted).await {
                Ok(()) => data.apps = client.apps_listing().await.ok(),
                Err(error) if error.vault_may_have_landed() => {
                    data.apps = client.apps_listing().await.ok();
                    if data.apps.is_some() {
                        data.access_error = Some(MAY_HAVE_CHANGED.into());
                    } else {
                        data.error = Some(MAY_HAVE_CHANGED.into());
                    }
                }
                Err(error) => data.access_error = Some(error.vault_message()),
            }
        }
        InboxRequest::Mail {
            provider,
            reconnect,
            hint,
        } => {
            let started = match reconnect {
                Some(id) => mail.reconnect(provider.mail(), &id).await,
                None => mail.start(provider.mail()).await,
            }
            .map_err(|_| LOGIN_ERROR)?;
            let guard = Login(mail, started.id);
            launch(provider, &started.auth_url, hint.as_deref()).await?;
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                match mail.attempt(&guard.1).map_err(|_| LOGIN_ERROR)?.state {
                    AttemptState::Pending => {}
                    AttemptState::Connected => return Ok(()),
                    _ => return Err(LOGIN_ERROR),
                }
            }
            return Err(TIMEOUT);
        }
        InboxRequest::Calendar { hint } => {
            let server = server.ok_or(CALENDAR_ERROR)?;
            let before = server
                .fetch_google_sync_state()
                .await
                .map_err(|_| CALENDAR_ERROR)?;
            let start = server
                .start_google_oauth(hint.as_deref())
                .await
                .map_err(|_| LOGIN_ERROR)?;
            launch(InboxProvider::Google, &start.auth_url, None).await?;
            for _ in 0..60 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if let Ok(now) = server.fetch_google_sync_state().await {
                    if signed_in(&before, &now, hint.as_deref()) {
                        return Ok(());
                    }
                }
            }
            return Err(TIMEOUT);
        }
        InboxRequest::Pause { account, paused } => server
            .ok_or(CALENDAR_ERROR)?
            .set_google_paused(&account, paused)
            .await
            .map_err(|_| "Couldn’t update Calendar sync.")?,
        InboxRequest::Show { id, enabled } => {
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err("Invalid calendar. Refresh to try again.");
            }
            server
                .ok_or(CALENDAR_ERROR)?
                .patch_google_calendar(&id, enabled)
                .await
                .map_err(|_| "Couldn’t update this calendar.")?;
        }
        InboxRequest::Sync => server
            .ok_or(CALENDAR_ERROR)?
            .force_google_sync()
            .await
            .map_err(|_| "Couldn’t start calendar sync.")?,
        InboxRequest::Disconnect {
            provider,
            mail: id,
            calendar,
        } => {
            if let Some(id) = id {
                mail.disconnect(provider.mail(), &id)
                    .await
                    .map_err(|_| "Couldn’t disconnect mail.")?;
            }
            if let Some(account) = calendar {
                server
                    .ok_or(CALENDAR_ERROR)?
                    .disconnect_google(&account)
                    .await
                    .map_err(|_| "Couldn’t disconnect Calendar. Refresh and try again.")?;
                data.disconnected = Some(account);
            }
        }
    }
    Ok(())
}

struct Login<'a>(&'a Connections, String);

impl Drop for Login<'_> {
    fn drop(&mut self) {
        self.0.cancel(&self.1);
    }
}

fn signed_in(
    before: &[GoogleCalendarSyncState],
    now: &[GoogleCalendarSyncState],
    hint: Option<&str>,
) -> bool {
    now.iter().any(|state| {
        state.is_connected()
            && hint.is_none_or(|hint| {
                state
                    .email()
                    .is_some_and(|email| email.eq_ignore_ascii_case(hint))
            })
            && !before.iter().any(|old| {
                old.account_id() == state.account_id()
                    && old.is_connected()
                    && old.last_synced_at >= state.last_synced_at
            })
    })
}

fn login_url(
    provider: InboxProvider,
    url: &str,
    hint: Option<&str>,
) -> Result<reqwest::Url, Failure> {
    let mut url = reqwest::Url::parse(url).map_err(|_| OPEN_ERROR)?;
    let host = match provider {
        InboxProvider::Google => "accounts.google.com",
        InboxProvider::Microsoft => "login.microsoftonline.com",
    };
    if url.scheme() != "https"
        || url.host_str() != Some(host)
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(OPEN_ERROR);
    }
    if let Some(hint) = hint.filter(|h| !h.trim().is_empty()) {
        if !url.query_pairs().any(|(key, _)| key == "login_hint") {
            url.query_pairs_mut().append_pair("login_hint", hint);
        }
    }
    Ok(url)
}

async fn launch(provider: InboxProvider, url: &str, hint: Option<&str>) -> Result<(), Failure> {
    let url = login_url(provider, url, hint)?;
    open_browser(url.as_str())
        .await
        .then_some(())
        .ok_or(OPEN_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_mock_http::{
        matchers::{method, path},
        Mock, MockServer, ResponseTemplate,
    };
    use bruhs_models::Calendar;

    #[test]
    fn inbox_browser_validates_provider_and_escapes_hint() {
        let provider = InboxProvider::Google;
        let base = "https://accounts.google.com/o/oauth2/v2/auth?scope=keep";
        let url = login_url(provider, base, Some("a+b@example.test")).unwrap();
        assert_eq!(
            url.query(),
            Some("scope=keep&login_hint=a%2Bb%40example.test")
        );
        assert_eq!(
            login_url(provider, url.as_str(), Some("other")).unwrap(),
            url
        );
        for url in [
            "http://accounts.google.com/",
            "file:///tmp/test",
            "https://accounts.google.com.invalid/",
            "https://other@accounts.google.com/",
            "https://accounts.google.com:8080/",
        ] {
            assert!(login_url(provider, url, None).is_err());
        }
        assert!(login_url(InboxProvider::Microsoft, base, None).is_err());
        assert!(login_url(
            InboxProvider::Microsoft,
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            None
        )
        .is_ok());
    }

    #[test]
    fn inbox_calendar_does_not_accept_another_accounts_sync() {
        let mut a =
            GoogleCalendarSyncState::connected(Some("a@example.test".into())).with_account("a");
        let b = GoogleCalendarSyncState::connected(Some("b@example.test".into())).with_account("b");
        let before = [a.clone(), b.clone()];
        a.last_synced_at = Some(100);
        assert!(!signed_in(&before, &[a.clone(), b], Some("b@example.test")));
        assert!(signed_in(&before, &[a], Some("A@example.test")));
        assert!(!signed_in(&before, &[], None));
    }

    #[tokio::test]
    async fn inbox_account_requests_stay_scoped_and_fail_closed() {
        let host = MockServer::start().await;
        let client = ServerClient::new(host.uri(), host.uri()).unwrap();
        let mail = Connections::in_memory();
        let account =
            GoogleCalendarSyncState::connected(Some("a@example.test".into())).with_account("a");
        let mut calendar = Calendar::new_google("a", "Events", true);
        calendar.id = "day".into();
        calendar.account = Some("a".into());
        for (verb, route, response) in [
            (
                "GET",
                "state",
                ResponseTemplate::new(200).set_body_json([account.clone()]),
            ),
            (
                "GET",
                "calendars",
                ResponseTemplate::new(200).set_body_json([calendar.clone()]),
            ),
            ("POST", "accounts/a/pause", ResponseTemplate::new(204)),
            ("POST", "accounts/a/resume", ResponseTemplate::new(204)),
            ("POST", "accounts/a/disconnect", ResponseTemplate::new(204)),
            (
                "POST",
                "sync",
                ResponseTemplate::new(503).set_body_string("private server diagnostic"),
            ),
            (
                "PATCH",
                "calendars/day",
                ResponseTemplate::new(200).set_body_json(calendar.clone()),
            ),
        ] {
            Mock::given(method(verb))
                .and(path(format!("/api/calendar/google/{route}")))
                .respond_with(response)
                .expect(1)
                .mount(&host)
                .await;
        }
        let data = execute(&mail, Some(&client), InboxRequest::List).await;
        assert!(data.error.is_none(), "{:?}", data.error);
        assert!(data.mail.unwrap().is_empty());
        assert_eq!(data.google.unwrap(), (vec![account], vec![calendar]));
        let mut data = InboxData::default();
        for request in [
            InboxRequest::Pause {
                account: "a".into(),
                paused: true,
            },
            InboxRequest::Pause {
                account: "a".into(),
                paused: false,
            },
            InboxRequest::Show {
                id: "day".into(),
                enabled: false,
            },
            InboxRequest::Disconnect {
                provider: InboxProvider::Google,
                calendar: Some("a".into()),
                mail: None,
            },
        ] {
            mutate(&mail, Some(&client), request, &mut data)
                .await
                .unwrap();
        }
        assert_eq!(data.disconnected.as_deref(), Some("a"));
        assert_eq!(
            mutate(&mail, Some(&client), InboxRequest::Sync, &mut data).await,
            Err("Couldn’t start calendar sync.")
        );
        assert!(mutate(
            &mail,
            Some(&client),
            InboxRequest::Show {
                id: "../bad".into(),
                enabled: false
            },
            &mut data
        )
        .await
        .is_err());
        let requests = host.received_requests().await.unwrap();
        assert_eq!(requests.len(), 7);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&requests[4].body).unwrap(),
            serde_json::json!({"sync_enabled":false})
        );
        let offline = execute(&mail, None, InboxRequest::List).await;
        assert!(offline.mail.is_some() && offline.google.is_none());
        assert_eq!(offline.error.as_deref(), Some(CALENDAR_ERROR));
    }

    fn grant_mailbox() -> InboxRequest {
        InboxRequest::SetMailboxAccess {
            mailbox_id: "sample-mail".into(),
            agent_id: "ash".into(),
            granted: true,
        }
    }

    #[tokio::test]
    async fn inbox_mailbox_access_posts_one_grant_and_reads_authoritative_state() {
        let host = MockServer::start().await;
        let client = ServerClient::new(host.uri(), host.uri()).unwrap();
        let listing = AppsListing {
            protocol: bruhs_models::crew::CREW_PROTOCOL,
            ..Default::default()
        };
        Mock::given(method("POST"))
            .and(path("/api/reactive/commands"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&host)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/apps"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&listing))
            .expect(1)
            .mount(&host)
            .await;
        let data = execute(&Connections::in_memory(), Some(&client), grant_mailbox()).await;
        assert!(data.access_error.is_none());
        assert_eq!(data.apps, Some(listing));
        let requests = host.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&requests[0].body).unwrap(),
            serde_json::json!({"action":"set_app_grant","agent_id":"ash","granted":true,
                "grant":{"type":"mailbox","mailbox_id":"sample-mail"}})
        );
    }

    #[tokio::test]
    async fn inbox_mailbox_access_does_not_repost_on_refusal_or_lost_connection() {
        let host = MockServer::start().await;
        let client = ServerClient::new(host.uri(), host.uri()).unwrap();
        Mock::given(method("POST"))
            .and(path("/api/reactive/commands"))
            .respond_with(ResponseTemplate::new(403).set_body_string("private details"))
            .expect(1)
            .mount(&host)
            .await;
        let data = execute(&Connections::in_memory(), Some(&client), grant_mailbox()).await;
        assert!(!data.access_error.unwrap().contains("private details"));
        assert!(data.apps.is_none());
        assert_eq!(host.received_requests().await.unwrap().len(), 1);
        drop(host);
        let data = execute(&Connections::in_memory(), Some(&client), grant_mailbox()).await;
        assert_eq!(data.error.as_deref(), Some(MAY_HAVE_CHANGED));
        assert!(data.apps.is_none(), "a failed read is not a server listing");
    }

    #[tokio::test]
    async fn inbox_mailbox_access_lost_reply_reads_once_without_replaying_the_write() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let client = ServerClient::new(&url, &url).unwrap();
        let server = tokio::spawn(async move {
            for expected in ["POST /api/reactive/commands", "GET /api/apps"] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = String::new();
                BufReader::new(&mut stream)
                    .read_line(&mut request)
                    .await
                    .unwrap();
                assert_eq!(request, format!("{expected} HTTP/1.1\r\n"));
                if expected.starts_with("GET") {
                    let body = r#"{"protocol":42,"bruhs":[{"name":"Ash","agent_id":"ash","mail":["sample-mail"]}]}"#;
                    stream
                        .write_all(
                            format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                }
            }
        });
        tokio::time::timeout(Duration::from_secs(5), async {
            let data = execute(&Connections::in_memory(), Some(&client), grant_mailbox()).await;
            server.await.unwrap();
            assert_eq!(data.access_error.as_deref(), Some(MAY_HAVE_CHANGED));
            assert_eq!(data.apps.unwrap().bruhs[0].mail, ["sample-mail"]);
        })
        .await
        .expect("grant reconciliation");
    }

    #[tokio::test]
    async fn inbox_calendar_stream_reports_unreadable_updates_without_waiting_for_an_event() {
        let (tx, rx) = mpsc::channel(2);
        let task = tokio::spawn(std::future::pending::<()>());
        let mut stream = Stream {
            rx,
            _cancel: Cancel(task.abort_handle()),
        };
        tx.send(SseMessage::Disconnected).await.unwrap();
        tx.send(SseMessage::Undecodable).await.unwrap();
        drop(tx);
        let batch = stream.next().await.expect("calendar may be out of date");
        assert!(batch.unreadable);
        assert!(batch.events.is_empty());
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn inbox_calendar_stream_is_ordered_and_bounded() {
        let host = MockServer::start().await;
        let mut body = String::new();
        for i in 0..150 {
            if i == 72 {
                body.push_str("data: {invalid}\n\n");
            }
            let event = CalendarSyncEvent::EventDeleted {
                google_event_id: i.to_string(),
                calendar_id: Some("first".into()),
            };
            body.push_str(&format!(
                "data: {}\n\n",
                serde_json::to_string(&event).unwrap()
            ));
        }
        Mock::given(method("GET"))
            .and(path("/api/calendar/events/stream"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/event-stream"))
            .mount(&host)
            .await;
        let mut stream =
            Stream::start(Arc::new(ServerClient::new(host.uri(), host.uri()).unwrap()));
        let mut count = 0;
        let mut warnings = 0;
        while count < 150 {
            let batch = tokio::time::timeout(Duration::from_secs(5), stream.next())
                .await
                .unwrap()
                .unwrap();
            warnings += usize::from(batch.unreadable);
            let size = batch.events.len() + usize::from(batch.unreadable);
            assert!((1..=64).contains(&size));
            for event in batch.events {
                let CalendarSyncEvent::EventDeleted {
                    google_event_id, ..
                } = event
                else {
                    panic!("unexpected message")
                };
                assert_eq!(google_event_id, count.to_string());
                count += 1;
            }
        }
        assert_eq!(warnings, 1);
    }
}
