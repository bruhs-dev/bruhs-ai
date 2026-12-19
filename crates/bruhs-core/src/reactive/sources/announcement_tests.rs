//! New-mail announcements wake the matching mail routine early, no sooner
//! than a minute after its last poll started, and its events stay the same.

use super::nudge::MailNudges;
use super::tests::routine_on;
use super::*;
use crate::apps::{AppHttp, AppsHost};
use crate::mail::compose::test_support::ConnectedMail;
use crate::mail::gmail::GmailClient;
use crate::mail::outlook::OutlookClient;
use crate::secrets::{SecretManager, SecretStore};
use bruhs_mock_http::matchers::{method, path};
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
use bruhs_models::apps::{AppQuery, POLL_APP_MAIL};
use bruhs_models::base64::URL_SAFE_NO_PAD;
use bruhs_models::EpochMs;
use std::sync::Arc;
use tokio::time::{advance, timeout, Instant};

const LIMIT: Duration = Duration::from_secs(3_600);

fn nudges(mail: &crate::mail::MailRuntime, mailbox: &str) -> MailNudges {
    MailNudges {
        mailbox: mailbox.into(),
        announcements: mail.subscribe_new_mail(),
    }
}

/// How long `wait` took in virtual time, when `announce` runs `after` into it.
async fn waited(
    announce: &[(&str, Duration)],
    mailbox: &str,
    delay: Duration,
    poll_age: Duration,
) -> (Duration, bool) {
    let mail = ConnectedMail::gmail().await;
    let mut waiter = nudges(&mail.runtime, mailbox);
    // The last poll started `poll_age` ago.
    let started = Instant::now();
    advance(poll_age).await;
    let begun = Instant::now();
    let announcer = mail.runtime.clone();
    let schedule: Vec<(String, Duration)> = announce
        .iter()
        .map(|(id, at)| ((*id).to_owned(), *at))
        .collect();
    let task = tokio::spawn(async move {
        for (id, at) in schedule {
            tokio::time::sleep_until(begun + at).await;
            announcer.announce_new_mail(&id);
        }
    });
    let open = timeout(LIMIT, waiter.wait(delay, started)).await.unwrap();
    task.abort();
    (begun.elapsed(), open)
}

#[tokio::test(start_paused = true)]
async fn a_new_mail_announcement_runs_the_matching_mail_routine_early() {
    // A 300 s routine whose last poll started 0 s ago, announced at 90 s.
    let (took, _) = waited(
        &[("m1", Duration::from_secs(90))],
        "m1",
        Duration::from_secs(300),
        Duration::ZERO,
    )
    .await;
    assert_eq!(took, Duration::from_secs(90));
    // With no announcement it waits out its timer.
    let (took, _) = waited(&[], "m1", Duration::from_secs(300), Duration::ZERO).await;
    assert_eq!(took, Duration::from_secs(300));
}

#[tokio::test(start_paused = true)]
async fn announcements_respect_the_one_minute_spacing() {
    // Announced 10 s after the poll started: it polls at 60 s, not 10 s.
    let (took, _) = waited(
        &[("m1", Duration::from_secs(10))],
        "m1",
        Duration::from_secs(300),
        Duration::ZERO,
    )
    .await;
    assert_eq!(took, Duration::from_secs(60));
    // The routine's poll began 20 s before the wait: 40 s remain.
    let (took, _) = waited(
        &[("m1", Duration::ZERO)],
        "m1",
        Duration::from_secs(300),
        Duration::from_secs(20),
    )
    .await;
    assert_eq!(took, Duration::from_secs(40));
}

#[tokio::test(start_paused = true)]
async fn bursts_of_announcements_share_one_poll() {
    let mail = ConnectedMail::gmail().await;
    let mut waiter = nudges(&mail.runtime, "m1");
    let started = Instant::now();
    advance(Duration::from_secs(5)).await;
    mail.runtime.announce_new_mail("m1");
    // More announcements arrive while that nudge sits out its spacing.
    let announcer = mail.runtime.clone();
    let during = tokio::spawn(async move {
        tokio::time::sleep_until(started + Duration::from_secs(30)).await;
        announcer.announce_new_mail("m1");
        announcer.announce_new_mail("m1");
    });
    timeout(LIMIT, waiter.wait(Duration::from_secs(300), started))
        .await
        .unwrap();
    during.await.unwrap();
    assert_eq!(started.elapsed(), Duration::from_secs(60));
    // They shared that poll: the same waiter's next wait runs its whole
    // timer instead of polling again at once.
    let next = Instant::now();
    timeout(LIMIT, waiter.wait(Duration::from_secs(300), next))
        .await
        .unwrap();
    assert_eq!(next.elapsed(), Duration::from_secs(300));
}

#[tokio::test(start_paused = true)]
async fn other_mailboxes_and_sources_ignore_announcements() {
    let (took, open) = waited(
        &[("other", Duration::from_secs(70))],
        "m1",
        Duration::from_secs(300),
        Duration::ZERO,
    )
    .await;
    assert_eq!(took, Duration::from_secs(300));
    assert!(open);

    // With a mail runtime attached, only a mail source listens.
    let mail = ConnectedMail::gmail().await;
    let (_dir, runtime) = routine_on(&github("github-1")).await;
    assert!(MailNudges::subscribe(&runtime, &mail_source("m1").kind).is_none());
    runtime.attach_apps(host_with(&mail)).unwrap();
    assert!(MailNudges::subscribe(&runtime, &mail_source("m1").kind).is_some());
    for kind in [
        github("github-1").kind,
        SourceKind::Schedule { every_ms: 1_000 },
        SourceKind::Other,
    ] {
        assert!(MailNudges::subscribe(&runtime, &kind).is_none());
    }
}

/// Waits for real work (mailbox reads) on a paused clock, failing fast.
async fn eventually(mut ready: impl AsyncFnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !ready().await {
        assert!(std::time::Instant::now() < deadline, "never became ready");
        tokio::time::sleep(Duration::from_micros(50)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_github_routine_keeps_its_timing_while_mail_is_announced() {
    let mail = ConnectedMail::gmail().await;
    let source = github("github-1");
    let (_dir, runtime) = routine_on(&source).await;
    runtime.attach_apps(host_with(&mail)).unwrap();
    // Each poll ends by saving its status, which the runtime reports.
    let mut polls = runtime.watch_changes();
    let worker = tokio::spawn(drive(
        runtime.clone(),
        source.clone(),
        crate::http_client::client(),
    ));
    eventually(async || polls.has_changed().unwrap()).await;
    polls.borrow_and_update();
    // Announced for its own account name: a mail routine would poll at 60 s.
    mail.runtime.announce_new_mail("v1-g");
    advance(Duration::from_secs(100)).await;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(!polls.has_changed().unwrap());
    // It still polls on its own 300 s timer.
    advance(Duration::from_secs(250)).await;
    eventually(async || polls.has_changed().unwrap()).await;
    worker.abort();
}

#[tokio::test(start_paused = true)]
async fn a_lagging_announcement_feed_still_wakes_the_routine() {
    let mail = ConnectedMail::gmail().await;
    let mut waiter = nudges(&mail.runtime, "m1");
    for index in 0..1_000 {
        mail.runtime.announce_new_mail(&format!("other-{index}"));
    }
    let started = Instant::now();
    timeout(LIMIT, waiter.wait(Duration::from_secs(300), started))
        .await
        .unwrap();
    assert_eq!(started.elapsed(), Duration::from_secs(60));
}

fn host_with(mail: &ConnectedMail) -> AppsHost {
    let origin = "http://127.0.0.1:9";
    AppsHost::new(
        SecretManager::new(SecretStore::in_memory()).with_connections(mail.connections.clone()),
        AppHttp::with_upstream(([127, 0, 0, 1], 9).into()).unwrap(),
        Some(mail.runtime.clone()),
        Arc::new(GmailClient::for_test_origin(origin).unwrap()),
        Arc::new(OutlookClient::for_test_origin(origin).unwrap()),
    )
}

fn github(id: &str) -> EventSource {
    EventSource {
        id: id.into(),
        name: "Issues".into(),
        enabled: true,
        kind: SourceKind::AppPoll {
            app: "github".into(),
            account: "v1-g".into(),
            query: AppQuery::GithubIssues { repo: "o/r".into() },
            poll_ms: 300_000,
        },
    }
}

fn mail_source(mailbox: &str) -> EventSource {
    EventSource {
        id: "new-mail".into(),
        name: "New email".into(),
        enabled: true,
        kind: SourceKind::AppPoll {
            app: POLL_APP_MAIL.into(),
            account: mailbox.into(),
            query: AppQuery::NewMail,
            poll_ms: 300_000,
        },
    }
}

fn gmail_message(id: &str, thread: &str, at_ms: i64) -> Value {
    let text = "Hello";
    json!({
        "id": id, "threadId": thread, "internalDate": at_ms.to_string(),
        "labelIds": ["INBOX", "UNREAD"],
        "payload": {
            "partId": "", "mimeType": "text/plain",
            "headers": [
                {"name": "From", "value": "Bo Lee <bo@example.test>"},
                {"name": "To", "value": "you@example.test"},
                {"name": "Subject", "value": format!("About {thread}")},
                {"name": "Message-ID", "value": format!("<{id}@example.test>")},
                {"name": "Content-Type", "value": "text/plain; charset=utf-8"}
            ],
            "body": {"size": text.len(), "data": URL_SAFE_NO_PAD.encode(text)}
        }
    })
}

async fn serve(server: &MockServer, route: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(route.to_owned()))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

/// Every event the routine saved, as (key, payload).
async fn saved(runtime: &ReactiveRuntime) -> Vec<(String, Value)> {
    let mut events: Vec<_> = runtime
        .snapshot()
        .await
        .unwrap()
        .events
        .into_iter()
        .map(|event| (event.key, event.payload))
        .collect();
    events.sort_by(|a, b| a.0.cmp(&b.0));
    events
}

/// Lets real mailbox reads finish; the virtual clock only creeps forward.
async fn until(runtime: &ReactiveRuntime, ready: impl Fn(&[(String, Value)]) -> bool) {
    eventually(async || ready(&saved(runtime).await)).await;
}

/// A running mail routine, polled once for its baseline, then given one new
/// message and woken as `wake` says. Returns what it saved, once settled.
async fn routine_events(nudged: bool, now: i64) -> Vec<(String, Value)> {
    let mail = ConnectedMail::gmail().await;
    let server = MockServer::start().await;
    let origin = format!("http://{}", server.address());
    let host = AppsHost::new(
        SecretManager::new(SecretStore::in_memory()).with_connections(mail.connections.clone()),
        AppHttp::with_upstream(*server.address()).unwrap(),
        Some(mail.runtime.clone()),
        Arc::new(GmailClient::for_test_origin(&origin).unwrap()),
        Arc::new(OutlookClient::for_test_origin(&origin).unwrap()),
    );
    let mailbox = mail.mailbox.as_str().to_owned();
    let source = mail_source(&mailbox);
    let (_dir, runtime) = routine_on(&source).await;
    runtime.attach_apps(host).unwrap();

    serve(
        &server,
        "/gmail/v1/users/me/profile",
        json!({"emailAddress": "you@example.test", "historyId": "100"}),
    )
    .await;
    serve(
        &server,
        "/gmail/v1/users/me/threads",
        json!({"threads": [{"id": "old"}]}),
    )
    .await;
    let old = gmail_message("old-m", "old", now - 3_600_000);
    serve(
        &server,
        "/gmail/v1/users/me/threads/old",
        json!({"id": "old", "messages": [old]}),
    )
    .await;

    let worker = tokio::spawn(drive(
        runtime.clone(),
        source.clone(),
        crate::http_client::client(),
    ));
    // The baseline poll.
    eventually(async || {
        runtime
            .cursor(&source.id, "app_poll")
            .await
            .unwrap()
            .is_some()
    })
    .await;

    // One new thread arrives; an automatic check saved it.
    let later = now + 60_000;
    serve(
        &server,
        "/gmail/v1/users/me/history",
        json!({"historyId": "105", "history": [{"messagesAdded": [
            {"message": {"id": "fresh-m", "threadId": "fresh"}}
        ]}]}),
    )
    .await;
    let fresh = gmail_message("fresh-m", "fresh", later);
    serve(
        &server,
        "/gmail/v1/users/me/threads/fresh",
        json!({"id": "fresh", "messages": [fresh]}),
    )
    .await;
    advance(Duration::from_secs(90)).await;
    if nudged {
        mail.runtime.announce_new_mail(&mailbox);
    } else {
        // Nothing announces: only the routine's own timer fires.
        advance(Duration::from_secs(300)).await;
    }
    let announced = Instant::now();
    until(&runtime, |events| !events.is_empty()).await;
    if nudged {
        // Saved well before the routine's own 300 s timer could fire.
        assert!(announced.elapsed() < Duration::from_secs(100));
    }
    // Another timer round finds nothing more to emit.
    advance(Duration::from_secs(400)).await;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let events = saved(&runtime).await;
    worker.abort();
    events
}

#[tokio::test(start_paused = true)]
async fn nudged_polls_emit_the_same_events_as_timed_polls() {
    let now = EpochMs::now().as_millis();
    let timed = routine_events(false, now).await;
    let nudged = routine_events(true, now).await;
    assert_eq!(timed.len(), 1, "{timed:?}");
    assert_eq!(nudged.len(), 1, "{nudged:?}");
    // Mailbox ids differ per fixture; everything else must match.
    let normal = |events: &[(String, Value)]| -> Vec<(String, Value)> {
        events
            .iter()
            .map(|(key, payload)| {
                let mut payload = payload.clone();
                let mailbox = payload["mailbox"].as_str().unwrap().to_owned();
                payload["mailbox"] = json!("MAILBOX");
                payload["message_id"] = json!("MESSAGE");
                (key.replace(&mailbox, "MAILBOX"), payload)
            })
            .collect()
    };
    let (timed, nudged) = (normal(&timed), normal(&nudged));
    assert_eq!(timed, nudged);
}
