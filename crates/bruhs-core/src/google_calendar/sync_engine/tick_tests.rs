use super::*;
use crate::google_calendar::config::OAuthConfig;
use bruhs_mock_http::matchers::{method, path, query_param, query_param_is_missing};
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
use bruhs_models::{Calendar, EventSource};

struct Fixture {
    dir: bruhs_os::temp::TempDir,
    server: MockServer,
    engine: SyncEngine,
    cfg: OAuthConfig,
    client: CalendarClient,
}

/// Engine with fresh in-memory tokens and a temp state directory; never
/// touches the real keychain or `~/Library`.
async fn fixture() -> Fixture {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let tokens = TokenStore::in_memory();
    tokens
        .put(&TokenSet {
            access_token: "at-current".into(),
            refresh_token: "rt-current".into(),
            expires_at_ms: i64::MAX / 2,
            email: Some("test@example.com".into()),
            obtained_at_ms: 0,
            subject: None,
        })
        .await
        .unwrap();
    let server = MockServer::start().await;
    Fixture {
        engine: SyncEngine::new(tokens, CalendarFiles::at(dir.path())),
        cfg: OAuthConfig::for_test(&server.uri()),
        client: CalendarClient::with_base(server.uri()),
        server,
        dir,
    }
}

fn one_event_page(sync_token: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "items": [
            {
                "id": "evt-1",
                "status": "confirmed",
                "summary": "Sync",
                "start": { "dateTime": "2026-05-15T09:00:00Z" },
                "end":   { "dateTime": "2026-05-15T10:00:00Z" }
            }
        ],
        "nextSyncToken": sync_token
    }))
}

fn drain(rx: &mut broadcast::Receiver<CalendarSyncEvent>) -> Vec<CalendarSyncEvent> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        out.push(event);
    }
    out
}

async fn stored_token(f: &Fixture) -> Option<String> {
    f.engine
        .files
        .load_cursor(PRIMARY_CALENDAR)
        .await
        .unwrap()
        .sync_token
}

#[tokio::test]
async fn run_tick_emits_upserted_for_confirmed_items() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;

    let events = drain(&mut rx);
    assert!(matches!(
        events.as_slice(),
        [
            CalendarSyncEvent::SyncStarted { .. },
            CalendarSyncEvent::EventUpserted { .. },
            CalendarSyncEvent::SyncCompleted {
                upserted: 1,
                deleted: 0,
                ..
            },
        ]
    ));
    assert_eq!(stored_token(&f).await.as_deref(), Some("tok-1"));
}

/// A paused account keeps its sign-in but is neither synced nor
/// listed, and no stand-in sync time is announced for it.
#[tokio::test]
async fn a_paused_account_is_skipped() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .respond_with(one_event_page("tok-1"))
        .expect(0)
        .mount(&f.server)
        .await;
    f.engine.files.set_paused(true).await.unwrap();

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    f.engine.refresh_calendars(&f.cfg, &f.client).await;
    assert!(drain(&mut rx).is_empty());
    assert_eq!(stored_token(&f).await, None);
}

/// With nobody subscribed the fetched changes went nowhere, so the next
/// tick must fetch them again instead of continuing past them.
#[tokio::test]
async fn sync_token_is_held_until_changes_are_delivered() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;

    f.engine.run_tick(&f.cfg, &f.client).await;
    assert_eq!(stored_token(&f).await, None);

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(drain(&mut rx)
        .iter()
        .any(|e| matches!(e, CalendarSyncEvent::EventUpserted { .. })));
    assert_eq!(stored_token(&f).await.as_deref(), Some("tok-1"));
}

#[tokio::test]
async fn force_full_sync_ignores_the_stored_token_once() {
    let f = fixture().await;
    f.engine
        .files
        .save_cursor(
            PRIMARY_CALENDAR,
            SyncCursor {
                sync_token: Some("tok-old".into()),
                last_synced_at_ms: Some(1),
                window_listed_at_ms: None,
            },
        )
        .await
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-full"))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-full"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "items": [], "nextSyncToken": "tok-2" })),
        )
        .expect(1)
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.force_full_sync();
    f.engine.force.notified().await; // the permit force_full_sync left
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(drain(&mut rx)
        .iter()
        .any(|e| matches!(e, CalendarSyncEvent::EventUpserted { .. })));
    assert_eq!(stored_token(&f).await.as_deref(), Some("tok-full"));

    // The next ordinary tick continues from the new token.
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert_eq!(stored_token(&f).await.as_deref(), Some("tok-2"));
}

#[tokio::test]
async fn undelivered_full_sync_is_retried() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-full"))
        .expect(2)
        .mount(&f.server)
        .await;

    f.engine.force_full_sync();
    f.engine.run_tick(&f.cfg, &f.client).await; // nobody listening
    assert!(f.engine.full_resync.load(Ordering::SeqCst));

    let _rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(!f.engine.full_resync.load(Ordering::SeqCst));
}

#[tokio::test]
async fn corrupt_calendar_list_fails_the_tick_without_syncing() {
    let f = fixture().await;
    let list_path = f.dir.path().join("calendars.json");
    std::fs::write(&list_path, b"[{ broken").unwrap();
    Mock::given(method("GET"))
        .respond_with(one_event_page("tok-1"))
        .expect(0)
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(drain(&mut rx)
            .iter()
            .any(|e| matches!(e, CalendarSyncEvent::SyncFailed { message, .. } if message.contains("calendar list"))));
}

#[tokio::test]
async fn refresh_keeps_toggles_and_never_overwrites_a_corrupt_list() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [
                { "id": "me@example.com", "summary": "Me", "primary": true,
                  "backgroundColor": "#9fe1e7" },
                { "id": "team@group.calendar.google.com", "summary": "Team",
                  "backgroundColor": "#616161" }
            ]
        })))
        .mount(&f.server)
        .await;
    let team_local = Calendar {
        id: "local-team".into(),
        source: EventSource::Google,
        provider_id: Some("team@group.calendar.google.com".into()),
        name: "Team".into(),
        color: None,
        sync_enabled: true,
        primary: false,
        last_synced_at: Some(7),
        account: None,
    };
    f.engine
        .files
        .merge_calendars(move |_| vec![team_local])
        .await
        .unwrap();

    f.engine.refresh_calendars(&f.cfg, &f.client).await;
    let list = f.engine.files.load_calendars().await.unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].primary && list[0].sync_enabled);
    assert_eq!(
        list[0].color.as_deref(),
        Some("blueberry"),
        "Google's color"
    );
    let team = list.iter().find(|c| c.id == "local-team").unwrap();
    assert_eq!(team.color, None, "a grey calendar draws neutral");
    assert!(team.sync_enabled, "user toggle must survive a refresh");
    assert_eq!(team.last_synced_at, Some(7));

    let list_path = f.dir.path().join("calendars.json");
    std::fs::write(&list_path, b"not json").unwrap();
    let mut rx = f.engine.subscribe();
    f.engine.refresh_calendars(&f.cfg, &f.client).await;
    assert_eq!(std::fs::read(&list_path).unwrap(), b"not json");
    assert!(drain(&mut rx)
        .iter()
        .any(|e| matches!(e, CalendarSyncEvent::SyncFailed { .. })));
}

/// A record the sync engine delivered is not a local edit. Its stamps
/// must not be newer than the sync time the tick reports, or the next
/// remote change to it is mistaken for a conflict with local intent.
#[tokio::test]
async fn synced_records_are_not_newer_than_the_sync_that_delivered_them() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);
    let synced = events
        .iter()
        .find_map(|e| match e {
            CalendarSyncEvent::EventUpserted { event } => Some(event.as_ref().clone()),
            _ => None,
        })
        .expect("an upsert");
    let completed_at = events
        .iter()
        .find_map(|e| match e {
            CalendarSyncEvent::SyncCompleted { at_ms, .. } => {
                Some(EpochMs::saturating_from_f64(*at_ms).as_millis())
            }
            _ => None,
        })
        .expect("a completed sync");
    assert!(
        synced.updated_at <= completed_at,
        "{} > {completed_at}",
        synced.updated_at
    );
    assert!(synced.created_at <= completed_at);

    let mut remote = synced.clone();
    remote.start_at_ms += 3_600_000.0;
    assert!(
        !bruhs_models::should_defer_remote_event(&synced, &remote, Some(completed_at)),
        "an untouched synced event must take the remote change"
    );
}

/// A calendar that failed must leave the failure visible; a trailing
/// SyncCompleted would clear the error and report a stale success.
#[tokio::test]
async fn a_failed_calendar_does_not_report_a_completed_sync() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(503).set_body_string("backend unavailable"))
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);
    assert!(events.iter().any(
        |e| matches!(e, CalendarSyncEvent::SyncFailed { message, .. } if message.contains("503"))
    ));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, CalendarSyncEvent::SyncCompleted { .. })),
        "{events:?}"
    );
    assert_eq!(stored_token(&f).await, None);
}

/// The provider boundary is read-only: a sync issues only GET requests
/// to the Calendar API, never an insert, patch, update or delete.
#[tokio::test]
async fn a_sync_only_reads_from_the_provider() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{ "id": "primary", "summary": "Me", "primary": true }]
        })))
        .mount(&f.server)
        .await;

    let _rx = f.engine.subscribe();
    f.engine.refresh_calendars(&f.cfg, &f.client).await;
    f.engine.run_tick(&f.cfg, &f.client).await;
    f.engine.force_full_sync();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let requests = f.server.received_requests().await.unwrap();
    assert!(requests.len() >= 3, "{}", requests.len());
    for request in requests {
        assert_eq!(request.method.as_str(), "GET", "{}", request.url);
    }
}

async fn save_token_cursor(f: &Fixture, window_listed_at_ms: Option<i64>) {
    f.engine
        .files
        .save_cursor(
            PRIMARY_CALENDAR,
            SyncCursor {
                sync_token: Some("tok-old".into()),
                last_synced_at_ms: Some(1),
                window_listed_at_ms,
            },
        )
        .await
        .unwrap();
}

fn empty_changes(next: &str) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_json(serde_json::json!({ "items": [], "nextSyncToken": next }))
}

async fn stored_cursor(f: &Fixture) -> SyncCursor {
    f.engine.files.load_cursor(PRIMARY_CALENDAR).await.unwrap()
}

/// CAL-12: a sync token only reports changes, so instances of an
/// unchanged recurring series that slide into the window would never
/// arrive. A day-old window is listed again, and the incremental token
/// chain continues from the changes listing, not the window's token.
#[tokio::test]
async fn a_stale_window_is_listed_again_without_breaking_the_token_chain() {
    let f = fixture().await;
    let day_ms = 86_400_000;
    save_token_cursor(&f, Some(Timestamp::now().as_millis() - 2 * day_ms)).await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-old"))
        .respond_with(empty_changes("tok-2"))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-window"))
        .expect(1)
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    let before = Timestamp::now().as_millis();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, CalendarSyncEvent::EventUpserted { .. })),
        "a day-old window was not listed again: {events:?}"
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, CalendarSyncEvent::SyncCompleted { upserted: 1, .. })));
    let cursor = stored_cursor(&f).await;
    assert_eq!(cursor.sync_token.as_deref(), Some("tok-2"));
    assert!(cursor.window_listed_at_ms.is_some_and(|at| at >= before));

    // The window request covers the month grid ahead.
    let requests = f.server.received_requests().await.unwrap();
    let window = requests
        .iter()
        .find(|r| !r.url.query().unwrap_or_default().contains("syncToken"))
        .expect("a window request");
    let time_max = window
        .url
        .query_pairs()
        .find(|(k, _)| k == "timeMax")
        .map(|(_, v)| bruhs_time::Zoned::parse_rfc3339(&v).unwrap())
        .expect("timeMax");
    assert!(
        time_max.as_millis() >= before + (SYNC_WINDOW_FUTURE_DAYS - 1) * day_ms,
        "{time_max}"
    );
}

/// A window listed within the last day is not listed again.
#[tokio::test]
async fn a_fresh_window_continues_by_sync_token_only() {
    let f = fixture().await;
    let listed_at = Timestamp::now().as_millis() - 3_600_000;
    save_token_cursor(&f, Some(listed_at)).await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-old"))
        .respond_with(empty_changes("tok-2"))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-window"))
        .expect(0)
        .mount(&f.server)
        .await;

    let _rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let cursor = stored_cursor(&f).await;
    assert_eq!(cursor.sync_token.as_deref(), Some("tok-2"));
    assert_eq!(cursor.window_listed_at_ms, Some(listed_at));
}

/// A cursor saved before the sliding window has no listing time, so the
/// first tick after an upgrade lists the window once.
#[tokio::test]
async fn a_cursor_from_before_the_sliding_window_lists_the_window_once() {
    let f = fixture().await;
    let cursors = f.dir.path().join("cursors");
    save_token_cursor(&f, None).await;
    let files: Vec<_> = std::fs::read_dir(&cursors)
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert_eq!(files.len(), 1);
    // The shape written by older builds.
    std::fs::write(
        files[0].path(),
        r#"{ "sync_token": "tok-old", "last_synced_at_ms": 1 }"#,
    )
    .unwrap();
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-old"))
        .respond_with(empty_changes("tok-2"))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-2"))
        .respond_with(empty_changes("tok-3"))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-window"))
        .expect(1)
        .mount(&f.server)
        .await;

    let _rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert_eq!(stored_cursor(&f).await.sync_token.as_deref(), Some("tok-3"));
    let window_requests = f
        .server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| !r.url.query().unwrap_or_default().contains("syncToken"))
        .count();
    assert_eq!(
        window_requests, 1,
        "a cursor from before the sliding window lists the window once"
    );
}

/// A window listing nobody heard is listed again on the next tick.
#[tokio::test]
async fn an_undelivered_window_listing_is_retried() {
    let f = fixture().await;
    save_token_cursor(&f, None).await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param("syncToken", "tok-old"))
        .respond_with(empty_changes("tok-old"))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(query_param_is_missing("syncToken"))
        .respond_with(one_event_page("tok-window"))
        .expect(2)
        .mount(&f.server)
        .await;

    f.engine.run_tick(&f.cfg, &f.client).await; // nobody listening
    assert_eq!(stored_cursor(&f).await.window_listed_at_ms, None);
    let _rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(
        stored_cursor(&f).await.window_listed_at_ms.is_some(),
        "a delivered window listing records its time"
    );
}

const WORK: &str = "0123456789abcdef";

/// Adds the registry account [`WORK`] with tokens `at-work`.
async fn add_work_account(f: &Fixture) -> AccountStore {
    let work = f.engine.account(&AccountSlot::Account(WORK.into()));
    work.tokens
        .put(&TokenSet {
            access_token: "at-work".into(),
            refresh_token: "rt-work".into(),
            expires_at_ms: i64::MAX / 2,
            email: Some("work@example.com".into()),
            obtained_at_ms: 0,
            subject: Some("sub-work".into()),
        })
        .await
        .unwrap();
    f.engine
        .files
        .upsert_account(crate::google_calendar::accounts::AccountRecord {
            key: WORK.into(),
            subject: "sub-work".into(),
            email: Some("work@example.com".into()),
        })
        .await
        .unwrap();
    work
}

fn page_with(event_id: &str, sync_token: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "items": [{
            "id": event_id,
            "status": "confirmed",
            "summary": "Standup",
            "start": { "dateTime": "2026-05-15T09:00:00Z" },
            "end":   { "dateTime": "2026-05-15T10:00:00Z" }
        }],
        "nextSyncToken": sync_token
    }))
}

/// Two accounts each sync their own "primary" calendar with their own
/// token; the same invitation in both arrives once per calendar, and
/// neither account's cursor or list touches the other's.
#[tokio::test]
async fn two_accounts_sync_side_by_side_without_colliding() {
    use bruhs_mock_http::matchers::header;
    let f = fixture().await;
    let work = add_work_account(&f).await;
    let home = Calendar {
        id: "home-primary".into(),
        source: EventSource::Google,
        provider_id: Some("primary".into()),
        name: "Home".into(),
        color: None,
        sync_enabled: true,
        primary: true,
        last_synced_at: None,
        account: None,
    };
    f.engine
        .files
        .merge_calendars(move |_| vec![home])
        .await
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/users/me/calendarList"))
        .and(header("authorization", "Bearer at-work"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{ "id": "primary", "summary": "Work", "primary": true }]
        })))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(header("authorization", "Bearer at-current"))
        .respond_with(page_with("shared-invite", "tok-home"))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .and(header("authorization", "Bearer at-work"))
        .respond_with(page_with("shared-invite", "tok-work"))
        .mount(&f.server)
        .await;

    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);

    let work_list = work.files.load_calendars().await.unwrap();
    assert_eq!(work_list.len(), 1);
    assert_eq!(work_list[0].account.as_deref(), Some(WORK));
    let work_calendar = work_list[0].id.clone();
    assert_ne!(work_calendar, "home-primary");

    let upserted: Vec<Option<String>> = events
        .iter()
        .filter_map(|e| match e {
            CalendarSyncEvent::EventUpserted { event } => Some(event.calendar_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        upserted,
        vec![Some("home-primary".to_owned()), Some(work_calendar)],
        "{events:?}"
    );
    let completed: Vec<Option<&str>> = events
        .iter()
        .filter(|e| matches!(e, CalendarSyncEvent::SyncCompleted { .. }))
        .map(CalendarSyncEvent::account)
        .collect();
    assert_eq!(completed, vec![Some("default"), Some(WORK)]);
    assert!(events.iter().any(|e| matches!(
        e,
        CalendarSyncEvent::CalendarsRefreshed { account: Some(a), .. } if a == WORK
    )));

    assert_eq!(stored_token(&f).await.as_deref(), Some("tok-home"));
    assert_eq!(
        work.files
            .load_cursor(PRIMARY_CALENDAR)
            .await
            .unwrap()
            .sync_token
            .as_deref(),
        Some("tok-work")
    );
}

/// A delete names the calendar it came from.
#[tokio::test]
async fn a_delete_names_its_calendar() {
    let f = fixture().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{ "id": "gone", "status": "cancelled" }],
            "nextSyncToken": "tok-1"
        })))
        .mount(&f.server)
        .await;
    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    assert!(drain(&mut rx).contains(&CalendarSyncEvent::EventDeleted {
        google_event_id: "gone".into(),
        calendar_id: Some(PRIMARY_CALENDAR.into()),
    }));
}

/// A registry account whose keychain item is gone reports its own
/// failure; the legacy account still completes.
#[tokio::test]
async fn one_accounts_missing_sign_in_does_not_stop_the_other() {
    let f = fixture().await;
    let work = add_work_account(&f).await;
    work.tokens.delete().await.unwrap();
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;
    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        CalendarSyncEvent::SyncFailed { account: Some(a), .. } if a == WORK
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        CalendarSyncEvent::SyncCompleted { account: Some(a), .. } if a == "default"
    )));
}

/// Only a registry account, no legacy tokens: it syncs alone.
#[tokio::test]
async fn a_registry_account_syncs_without_a_legacy_account() {
    let f = fixture().await;
    f.engine.tokens.delete().await.unwrap();
    let _work = add_work_account(&f).await;
    Mock::given(method("GET"))
        .and(path("/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [{ "id": "primary", "summary": "Work", "primary": true }]
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(one_event_page("tok-1"))
        .mount(&f.server)
        .await;
    let mut rx = f.engine.subscribe();
    f.engine.run_tick(&f.cfg, &f.client).await;
    let events = drain(&mut rx);
    let accounts: Vec<Option<&str>> = events
        .iter()
        .filter(|e| e.is_status())
        .map(CalendarSyncEvent::account)
        .collect();
    assert_eq!(accounts, vec![Some(WORK), Some(WORK)], "{events:?}");
}

#[tokio::test]
async fn without_tokens_a_tick_completes_quietly() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let server = MockServer::start().await;
    let engine = SyncEngine::new(TokenStore::in_memory(), CalendarFiles::at(dir.path()));
    let mut rx = engine.subscribe();
    engine
        .run_tick(
            &OAuthConfig::for_test(&server.uri()),
            &CalendarClient::with_base(server.uri()),
        )
        .await;
    assert!(matches!(
        drain(&mut rx).as_slice(),
        [
            CalendarSyncEvent::SyncStarted { .. },
            CalendarSyncEvent::SyncCompleted { upserted: 0, .. }
        ]
    ));
    assert!(server.received_requests().await.unwrap().is_empty());
}
