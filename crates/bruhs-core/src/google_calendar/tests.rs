use super::*;

fn handle(config: Option<OAuthConfig>, dir: &std::path::Path) -> GoogleCalendarHandle {
    GoogleCalendarHandle::new(config, TokenStore::in_memory(), CalendarFiles::at(dir))
}

fn calendar(id: &str) -> bruhs_models::Calendar {
    bruhs_models::Calendar {
        id: id.into(),
        source: bruhs_models::EventSource::Google,
        provider_id: Some(id.into()),
        name: id.into(),
        color: None,
        sync_enabled: false,
        primary: false,
        last_synced_at: None,
        account: None,
    }
}

#[test]
fn start_oauth_returns_url_and_state_when_configured() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let handle = handle(Some(OAuthConfig::for_test("http://example")), tmp.path());
    let resp = handle.start_oauth(None).unwrap();
    assert!(resp.auth_url.contains("client_id=test-client-id"));
    assert!(!resp.state.is_empty());
}

/// Building a handle (even a configured one) must not need a runtime:
/// the desktop app constructs it before entering one.
#[test]
fn constructing_a_configured_handle_needs_no_runtime() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let handle = handle(Some(OAuthConfig::for_test("http://example")), tmp.path());
    assert!(!handle.started.load(Ordering::SeqCst));
}

#[test]
fn start_background_spawns_once_and_only_when_configured() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let unconfigured = handle(None, tmp.path());
    unconfigured.start_background(runtime.handle());
    assert!(!unconfigured.started.load(Ordering::SeqCst));

    let configured = handle(
        Some(OAuthConfig::for_test("http://127.0.0.1:9")),
        tmp.path(),
    );
    configured.start_background(runtime.handle());
    configured.start_background(runtime.handle());
    assert!(configured.started.load(Ordering::SeqCst));
}

#[tokio::test]
async fn state_reflects_stored_tokens() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let handle = handle(None, tmp.path());
    assert!(handle.state().await.is_empty());
    handle
        .engine
        .tokens()
        .put(&TokenSet {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at_ms: 0,
            email: Some("me@example.com".into()),
            obtained_at_ms: 0,
            subject: None,
        })
        .await
        .unwrap();
    let state = handle.state().await;
    assert_eq!(state.len(), 1);
    assert!(state[0].is_connected());
    assert_eq!(state[0].email(), Some("me@example.com"));
    assert_eq!(state[0].account_id(), bruhs_models::LEGACY_GOOGLE_ACCOUNT);

    assert!(!state[0].paused);

    handle.set_paused("default", true).await.unwrap();
    assert!(handle.state().await[0].paused, "pausing keeps the account");
    handle.set_paused("default", false).await.unwrap();
    assert!(!handle.state().await[0].paused);
    handle.set_paused("default", true).await.unwrap();
    assert!(handle.set_paused("0123456789abcdef", true).await.is_err());

    handle.disconnect("default").await.unwrap();
    assert!(handle.state().await.is_empty());
    assert!(
        !handle.engine.files().paused().await.unwrap(),
        "disconnecting forgets the pause"
    );
}

#[tokio::test]
async fn patch_calendar_updates_and_reports_unknown_ids() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let handle = handle(None, tmp.path());
    handle
        .engine
        .files()
        .merge_calendars(|_| vec![calendar("one")])
        .await
        .unwrap();
    let mut rx = handle.subscribe();
    let patched = handle.patch_calendar("one", true).await.unwrap().unwrap();
    assert!(patched.sync_enabled);
    assert!(matches!(
        rx.try_recv(),
        Ok(bruhs_models::CalendarSyncEvent::CalendarsRefreshed { .. })
    ));
    assert!(handle
        .patch_calendar("missing", true)
        .await
        .unwrap()
        .is_none());
    assert!(handle.list_calendars().await.unwrap()[0].sync_enabled);
}

#[tokio::test]
async fn corrupt_calendar_list_surfaces_as_an_error() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(tmp.path().join("calendars.json"), b"oops").unwrap();
    let handle = handle(None, tmp.path());
    assert!(matches!(
        handle.list_calendars().await,
        Err(HandleError::Storage(CursorError::Corrupt { .. }))
    ));
    assert!(matches!(
        handle.patch_calendar("one", true).await,
        Err(HandleError::Storage(CursorError::Corrupt { .. }))
    ));
}

#[tokio::test]
async fn complete_oauth_rejects_unknown_state() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let handle = handle(Some(OAuthConfig::for_test("http://example")), tmp.path());
    let err = handle
        .complete_oauth("any-code", "never-issued")
        .await
        .unwrap_err();
    assert!(matches!(err, HandleError::InvalidState));
}

// ── Several accounts ────────────────────────────────────────────────

use bruhs_mock_http::matchers::{method, path};
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};

struct Signin {
    _tmp: bruhs_os::temp::TempDir,
    root: std::path::PathBuf,
    server: MockServer,
    handle: GoogleCalendarHandle,
}

async fn signin_fixture() -> Signin {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let server = MockServer::start().await;
    let handle = handle(Some(OAuthConfig::for_test(&server.uri())), tmp.path());
    Signin {
        root: tmp.path().to_path_buf(),
        _tmp: tmp,
        server,
        handle,
    }
}

/// Sign in through the mock Google as `sub` / `email`; the access
/// token is `at-{sub}`.
async fn sign_in(f: &Signin, sub: &str, email: &str) -> String {
    f.server.reset().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": format!("at-{sub}"),
            "refresh_token": format!("rt-{sub}"),
            "expires_in": 3600
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/userinfo"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "sub": sub, "email": email })),
        )
        .mount(&f.server)
        .await;
    let started = f.handle.start_oauth(Some(email)).unwrap();
    assert!(started.auth_url.contains("login_hint="));
    f.handle
        .complete_oauth("code", &started.state)
        .await
        .unwrap()
}

/// Tokens an older build saved: no subject.
async fn legacy_connection(f: &Signin, email: &str) {
    f.handle
        .engine
        .tokens()
        .put(&TokenSet {
            access_token: "at-old".into(),
            refresh_token: "rt-old".into(),
            expires_at_ms: i64::MAX / 2,
            email: Some(email.into()),
            obtained_at_ms: 0,
            subject: None,
        })
        .await
        .unwrap();
}

async fn primary_list(files: &CalendarFiles, id: &str) {
    let calendar = bruhs_models::Calendar {
        provider_id: Some("primary".into()),
        primary: true,
        sync_enabled: true,
        ..calendar(id)
    };
    files
        .merge_calendars(move |_| vec![calendar])
        .await
        .unwrap();
}

#[tokio::test]
async fn the_first_account_takes_the_legacy_slot() {
    let f = signin_fixture().await;
    assert_eq!(sign_in(&f, "s1", "me@example.com").await, "default");
    let stored = f.handle.engine.tokens().get().await.unwrap();
    assert_eq!(stored.subject.as_deref(), Some("s1"));
    assert!(!f.root.join("accounts.json").exists(), "no registry needed");
}

/// An existing single-account user keeps working: signing in again as
/// the same address updates the legacy slot (matched by address, since
/// old tokens have no subject) and adds no account.
#[tokio::test]
async fn re_adding_the_legacy_account_updates_it_in_place() {
    let f = signin_fixture().await;
    legacy_connection(&f, "Me@Example.com").await;
    primary_list(f.handle.engine.files(), "home").await;
    assert_eq!(sign_in(&f, "s1", "me@example.com").await, "default");
    let stored = f.handle.engine.tokens().get().await.unwrap();
    assert_eq!(stored.refresh_token, "rt-s1");
    assert_eq!(stored.subject.as_deref(), Some("s1"));
    let state = f.handle.state().await;
    assert_eq!(state.len(), 1);
    // Its calendars (and toggles) were kept.
    assert_eq!(state[0].calendars[0].id, "home");
    // Next time it matches by subject even if the address changed.
    assert_eq!(sign_in(&f, "s1", "renamed@example.com").await, "default");
    assert_eq!(f.handle.state().await.len(), 1);
}

#[tokio::test]
async fn a_second_account_connects_beside_the_first_and_updates_in_place() {
    let f = signin_fixture().await;
    legacy_connection(&f, "home@example.com").await;
    let work = sign_in(&f, "s-work", "work@example.com").await;
    assert_eq!(
        AccountSlot::from_id(&work),
        Some(AccountSlot::for_subject("s-work"))
    );
    let state = f.handle.state().await;
    let accounts: Vec<(&str, Option<&str>)> =
        state.iter().map(|s| (s.account_id(), s.email())).collect();
    assert_eq!(
        accounts,
        vec![
            ("default", Some("home@example.com")),
            (work.as_str(), Some("work@example.com")),
        ]
    );
    // The legacy tokens were not touched.
    let legacy = f.handle.engine.tokens().get().await.unwrap();
    assert_eq!(legacy.refresh_token, "rt-old");

    // The same account again: same slot, one registry row, new tokens.
    assert_eq!(sign_in(&f, "s-work", "work2@example.com").await, work);
    let records = f.handle.engine.files().load_accounts().await.unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].email.as_deref(), Some("work2@example.com"));
    let slot = AccountSlot::from_id(&work).unwrap();
    let stored = f.handle.engine.account(&slot).tokens.get().await.unwrap();
    assert_eq!(stored.access_token, "at-s-work");
    assert_eq!(f.handle.state().await.len(), 2);
}

#[tokio::test]
async fn disconnecting_one_account_leaves_the_other() {
    let f = signin_fixture().await;
    legacy_connection(&f, "home@example.com").await;
    let work = sign_in(&f, "s-work", "work@example.com").await;
    let work_slot = AccountSlot::from_id(&work).unwrap();
    let work_store = f.handle.engine.account(&work_slot);
    primary_list(f.handle.engine.files(), "home").await;
    primary_list(&work_store.files, "work").await;

    // Both have a "primary" calendar; both are listed, each with its
    // account, and a toggle finds the calendar's own account.
    let listed = f.handle.list_calendars().await.unwrap();
    let ids: Vec<(&str, Option<&str>)> = listed
        .iter()
        .map(|c| (c.id.as_str(), c.account.as_deref()))
        .collect();
    assert_eq!(
        ids,
        vec![("home", Some("default")), ("work", Some(work.as_str()))]
    );
    let mut rx = f.handle.subscribe();
    let patched = f
        .handle
        .patch_calendar("work", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(patched.account.as_deref(), Some(work.as_str()));
    assert!(matches!(
        rx.try_recv(),
        Ok(CalendarSyncEvent::CalendarsRefreshed { account: Some(a), .. }) if a == work
    ));
    assert!(f.handle.engine.files().load_calendars().await.unwrap()[0].sync_enabled);

    f.handle.disconnect(&work).await.unwrap();
    assert_eq!(
        rx.try_recv().unwrap(),
        CalendarSyncEvent::Disconnected {
            account: Some(work.clone())
        }
    );
    let state = f.handle.state().await;
    assert_eq!(state.len(), 1);
    assert_eq!(state[0].account_id(), "default");
    assert!(matches!(
        work_store.tokens.get().await,
        Err(TokenError::NotFound)
    ));
    assert!(!f.root.join("accounts").join(&work).exists());
    assert!(f
        .handle
        .engine
        .files()
        .load_accounts()
        .await
        .unwrap()
        .is_empty());
    assert_eq!(f.handle.list_calendars().await.unwrap().len(), 1);
    assert!(matches!(
        f.handle.disconnect(&work).await,
        Err(HandleError::UnknownAccount(_))
    ));

    // Disconnecting the legacy account leaves a registry account.
    let again = sign_in(&f, "s-work", "work@example.com").await;
    assert_eq!(again, work);
    f.handle.disconnect("default").await.unwrap();
    let state = f.handle.state().await;
    assert_eq!(state.len(), 1);
    assert_eq!(state[0].account_id(), work);
    assert!(!f.root.join("calendars.json").exists());
    assert!(matches!(
        f.handle.disconnect("nope").await,
        Err(HandleError::UnknownAccount(_))
    ));
}

/// With the legacy slot taken and no subject from Google, the tokens
/// have nowhere safe to go.
#[tokio::test]
async fn a_sign_in_without_an_identity_never_overwrites_the_legacy_slot() {
    let f = signin_fixture().await;
    legacy_connection(&f, "home@example.com").await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "at-x", "refresh_token": "rt-x", "expires_in": 3600
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&f.server)
        .await;
    let started = f.handle.start_oauth(None).unwrap();
    assert!(matches!(
        f.handle.complete_oauth("code", &started.state).await,
        Err(HandleError::UnknownIdentity)
    ));
    let legacy = f.handle.engine.tokens().get().await.unwrap();
    assert_eq!(legacy.refresh_token, "rt-old");
}
