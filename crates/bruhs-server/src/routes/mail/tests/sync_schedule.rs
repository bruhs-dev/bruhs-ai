//! The automatic-check schedule routes, the activity marks mail routes leave
//! and the environment switch.
use super::*;
use std::time::Duration;

const SECOND_TOKEN: &str = "synthetic-schedule-second-token";

/// Syncs the fixture's one Gmail account once; returns its mailbox id.
async fn synced(fixture: &Fixture) -> String {
    reply(
        fixture,
        "profile",
        json!({"emailAddress":"you@example.test","historyId":"100"}),
    )
    .await;
    reply(fixture, "threads", json!({"threads":[]})).await;
    fixture
        .client
        .sync_gmail(&fixture.request())
        .await
        .unwrap()
        .mailbox_id
}

fn schedule_url(fixture: &Fixture, mailbox: &str) -> String {
    format!(
        "{}/api/mail/mailboxes/{mailbox}/sync-schedule",
        fixture.base
    )
}

fn browse_query(host: &str) -> MailBrowseQuery {
    MailBrowseQuery {
        host_id: host.into(),
        query: String::new(),
        filter: bruhs_models::InboxFilter::All,
        page: 0,
        expected_revision: None,
    }
}

#[test]
fn auto_sync_switch_reads_zero_as_off() {
    assert!(crate::routes::mail::auto_sync_enabled(None));
    assert!(crate::routes::mail::auto_sync_enabled(Some("1")));
    assert!(crate::routes::mail::auto_sync_enabled(Some("")));
    assert!(crate::routes::mail::auto_sync_enabled(Some("false")));
    assert!(!crate::routes::mail::auto_sync_enabled(Some("0")));
}

#[tokio::test]
async fn sync_schedule_lists_connected_accounts_with_mode_and_scan_state() {
    let connections =
        bruhs_core::connections::Connections::test_connected(ServiceProvider::Gmail, TOKEN).await;
    connections
        .test_add_account(
            ServiceProvider::Gmail,
            SECOND_TOKEN,
            "second-connection",
            "second-subject",
            "second@example.test",
        )
        .await;
    let fixture = Fixture::with_connections(connections).await;
    let before = fixture.client.sync_schedule().await.unwrap();
    assert_eq!(before.len(), 2);
    // Nothing synced or reported yet: waiting, automatic, never scanned.
    for row in &before {
        assert_eq!(row.provider, ServiceProvider::Gmail);
        assert!(row.automatic && !row.active);
        assert_eq!(row.scan, MailScanState::NotStarted);
        assert_eq!(row.state, MailCheckState::Waiting);
        assert_eq!(row.last_check_ms, None);
        assert_eq!(row.next_check_ms, None);
        assert_eq!(row.last_error, None);
    }
    let ids: Vec<_> = before.iter().map(|row| row.mailbox_id.clone()).collect();
    assert!(ids[0] < ids[1], "{ids:?}");
    let accounts: Vec<_> = before
        .iter()
        .filter_map(|row| row.account.clone())
        .collect();
    assert!(accounts.contains(&"you@example.test".to_owned()));
    assert!(accounts.contains(&"second@example.test".to_owned()));

    // A first full scan finishes and marks that mailbox active.
    let mailbox = synced(&fixture).await;
    let after = fixture.client.sync_schedule().await.unwrap();
    let row = after.iter().find(|row| row.mailbox_id == mailbox).unwrap();
    assert_eq!(row.scan, MailScanState::Complete);
    assert!(row.active);
    let other = after.iter().find(|row| row.mailbox_id != mailbox).unwrap();
    assert_eq!(other.scan, MailScanState::NotStarted);
    assert!(!other.active);
}

/// A status as the scheduler reports it for the fixture's Gmail account.
fn reported(mailbox: &str, state: MailCheckState, next_check_ms: Option<i64>) -> MailSyncSchedule {
    MailSyncSchedule {
        mailbox_id: mailbox.into(),
        provider: ServiceProvider::Gmail,
        account: Some("you@example.test".into()),
        automatic: state != MailCheckState::ManualOnly,
        active: false,
        scan: MailScanState::Complete,
        state,
        last_check_ms: Some(1),
        next_check_ms,
        last_error: None,
    }
}

#[tokio::test]
async fn setting_manual_only_persists_and_is_reported() {
    let fixture = Fixture::new().await;
    let mailbox = synced(&fixture).await;
    let row = fixture
        .client
        .set_sync_schedule(&mailbox, false)
        .await
        .unwrap();
    assert_eq!(row.mailbox_id, mailbox);
    assert!(!row.automatic);
    assert_eq!(
        (row.state, row.next_check_ms),
        (MailCheckState::ManualOnly, None)
    );
    assert!(!fixture.runtime.automatic(&mailbox).await.unwrap());
    let listed = fixture.client.sync_schedule().await.unwrap();
    assert!(!listed[0].automatic);
    let row = fixture
        .client
        .set_sync_schedule(&mailbox, true)
        .await
        .unwrap();
    assert!(row.automatic);
    assert!(fixture.runtime.automatic(&mailbox).await.unwrap());

    // The answer never repeats the scheduler's stale wait: manual-only has
    // none, and turning checks back on leaves the next one to the scheduler.
    fixture.runtime.seed_schedule_status_for_tests(reported(
        &mailbox,
        MailCheckState::Waiting,
        Some(i64::MAX),
    ));
    let row = fixture
        .client
        .set_sync_schedule(&mailbox, false)
        .await
        .unwrap();
    assert_eq!(
        (row.automatic, row.state, row.next_check_ms),
        (false, MailCheckState::ManualOnly, None)
    );
    fixture.runtime.seed_schedule_status_for_tests(reported(
        &mailbox,
        MailCheckState::ManualOnly,
        None,
    ));
    let row = fixture
        .client
        .set_sync_schedule(&mailbox, true)
        .await
        .unwrap();
    assert_eq!(
        (row.automatic, row.state, row.next_check_ms),
        (true, MailCheckState::Waiting, None)
    );
    // A mailbox whose checks stopped stays stopped either way.
    let mut stopped = reported(&mailbox, MailCheckState::Stopped, None);
    stopped.last_error = Some("stopped".into());
    fixture.runtime.seed_schedule_status_for_tests(stopped);
    for automatic in [false, true] {
        let row = fixture
            .client
            .set_sync_schedule(&mailbox, automatic)
            .await
            .unwrap();
        assert_eq!(
            (row.automatic, row.state, row.next_check_ms),
            (automatic, MailCheckState::Stopped, None)
        );
    }
}

#[tokio::test]
async fn an_account_that_needs_sign_in_shows_as_stopped_with_guidance() {
    let connections =
        bruhs_core::connections::Connections::test_connected(ServiceProvider::Gmail, TOKEN).await;
    let fixture = Fixture::with_connections(connections.clone()).await;
    let mailbox = synced(&fixture).await;
    connections
        .test_needs_sign_in(ServiceProvider::Gmail, "synthetic-connection")
        .await;
    // The scheduler has stopped and forgotten the account: nothing reported.
    let rows = fixture.client.sync_schedule().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].mailbox_id, mailbox);
    assert_eq!(
        (rows[0].state, rows[0].next_check_ms),
        (MailCheckState::Stopped, None)
    );
    assert_eq!(
        rows[0].last_error.as_deref(),
        Some("Reconnect Gmail before syncing this mailbox.")
    );
    // The error the check stopped on wins over the general guidance, and a
    // status reported before the account lost its sign-in never shows as
    // still waiting.
    let permission = "Gmail did not permit this read.";
    let mut status = reported(&mailbox, MailCheckState::Waiting, Some(2));
    status.last_error = Some(permission.into());
    fixture.runtime.seed_schedule_status_for_tests(status);
    let rows = fixture.client.sync_schedule().await.unwrap();
    assert_eq!(
        (rows[0].state, rows[0].next_check_ms),
        (MailCheckState::Stopped, None)
    );
    assert_eq!(rows[0].last_error.as_deref(), Some(permission));
    let row = fixture
        .client
        .set_sync_schedule(&mailbox, false)
        .await
        .unwrap();
    assert_eq!(row.state, MailCheckState::Stopped);
    assert_eq!(row.last_error.as_deref(), Some(permission));
}

#[tokio::test]
async fn unknown_mailbox_and_invalid_body_are_rejected() {
    let fixture = Fixture::new().await;
    let mailbox = synced(&fixture).await;
    let unknown = fixture
        .http
        .put(schedule_url(&fixture, "no-such-mailbox"))
        .json(&json!({"automatic": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    for body in [
        json!({"automatic": false, "interval": 5}),
        json!({"automatic": "no"}),
        json!({}),
    ] {
        let response = fixture
            .http
            .put(schedule_url(&fixture, &mailbox))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{body}");
    }
    let response = fixture
        .http
        .put(schedule_url(&fixture, &mailbox))
        .header("content-type", "application/json")
        .body("not json")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(fixture.runtime.automatic(&mailbox).await.unwrap());
}

#[tokio::test]
async fn schedule_routes_require_owner_authorization() {
    let fixture = Fixture::new().await;
    let mailbox = synced(&fixture).await;
    // The same guard as every mail route: a foreign page never reaches them.
    let get = fixture
        .http
        .get(format!("{}/api/mail/sync-schedule", fixture.base))
        .header("origin", "https://foreign.example")
        .send()
        .await
        .unwrap();
    assert_eq!(get.status(), StatusCode::FORBIDDEN);
    for header in [
        ("origin", "https://foreign.example"),
        ("sec-fetch-site", "cross-site"),
    ] {
        let put = fixture
            .http
            .put(schedule_url(&fixture, &mailbox))
            .header(header.0, header.1)
            .json(&json!({"automatic": false}))
            .send()
            .await
            .unwrap();
        assert_eq!(put.status(), StatusCode::FORBIDDEN);
    }
    assert!(fixture.runtime.automatic(&mailbox).await.unwrap());
}

#[tokio::test]
async fn schedule_errors_never_include_provider_bodies() {
    // The scheduler builds `last_error` from the error's own text, so a
    // provider body never reaches it (core: schedule::run_tests, same test
    // name). The route adds nothing: it returns what was stored, exactly.
    let fixture = Fixture::new().await;
    let mailbox = synced(&fixture).await;
    let stored = "Gmail is limiting requests. Saved mail is unchanged; wait and retry sync.";
    fixture
        .runtime
        .seed_schedule_status_for_tests(MailSyncSchedule {
            mailbox_id: mailbox,
            provider: ServiceProvider::Gmail,
            account: Some("you@example.test".into()),
            automatic: true,
            active: false,
            scan: MailScanState::Complete,
            state: MailCheckState::Waiting,
            last_check_ms: Some(1),
            next_check_ms: Some(2),
            last_error: Some(stored.into()),
        });
    let rows = fixture.client.sync_schedule().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].last_error.as_deref(), Some(stored));
    let text = fixture
        .http
        .get(format!("{}/api/mail/sync-schedule", fixture.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!text.contains(TOKEN));
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()[0]["last_error"],
        stored
    );
}

#[tokio::test]
async fn browsing_a_mailbox_marks_it_active() {
    let fixture = Fixture::new().await;
    let mailbox = synced(&fixture).await;
    let marked = fixture.runtime.active_since(&mailbox).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    let host = fixture.runtime.host().as_str().to_owned();
    fixture
        .client
        .browse_mailbox(&mailbox, &browse_query(&host))
        .await
        .unwrap();
    let browsed = fixture.runtime.active_since(&mailbox).unwrap();
    assert!(browsed > marked);
    // A rejected request leaves no mark.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(fixture
        .client
        .browse_mailbox(&mailbox, &browse_query("another-host"))
        .await
        .is_err());
    assert!(fixture
        .client
        .browse_mailbox("no-such-mailbox", &browse_query(&host))
        .await
        .is_err());
    assert_eq!(fixture.runtime.active_since(&mailbox), Some(browsed));
    assert_eq!(fixture.runtime.active_since("no-such-mailbox"), None);
}
