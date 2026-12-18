use super::*;
use std::sync::Arc;

use bruhs_core::google_calendar::{
    cursor::CalendarFiles, tokens::TokenStore, GoogleCalendarHandle,
};

/// App state whose Google handle uses an in-memory keychain and a temp
/// directory, so tests never touch the real keychain or `~/Library`.
fn hermetic_state(dir: &std::path::Path) -> Arc<AppState> {
    let app = AppState::builder()
        .google_calendar(Arc::new(GoogleCalendarHandle::new(
            None,
            TokenStore::in_memory(),
            CalendarFiles::at(dir),
        )))
        .build();
    Arc::new(app)
}

#[tokio::test]
async fn get_state_lists_no_accounts_without_tokens() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let json = get_state(State(hermetic_state(tmp.path()))).await;
    assert!(json.0.is_empty());
}

/// Two accounts: the legacy one and a registry one. Disconnecting the
/// registry one through the route leaves the legacy one, and their
/// calendars (both "primary") are listed side by side until then.
#[tokio::test]
async fn disconnecting_one_account_leaves_the_other() {
    use bruhs_core::google_calendar::accounts::{AccountRecord, AccountSlot};
    use bruhs_core::google_calendar::tokens::TokenSet;
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let tokens = TokenStore::in_memory();
    let files = CalendarFiles::at(tmp.path());
    let work = AccountSlot::for_subject("sub-work");
    let token = |email: &str, subject: Option<&str>| TokenSet {
        access_token: "a".into(),
        refresh_token: "r".into(),
        expires_at_ms: 0,
        email: Some(email.into()),
        obtained_at_ms: 0,
        subject: subject.map(str::to_owned),
    };
    tokens.put(&token("home@example.com", None)).await.unwrap();
    tokens
        .for_slot(&work)
        .put(&token("work@example.com", Some("sub-work")))
        .await
        .unwrap();
    files
        .upsert_account(AccountRecord {
            key: work.id().to_owned(),
            subject: "sub-work".into(),
            email: Some("work@example.com".into()),
        })
        .await
        .unwrap();
    let primary = |id: &str| {
        let calendar = bruhs_models::Calendar {
            primary: true,
            ..bruhs_models::Calendar::new_google("primary", id, true)
        };
        move |_| vec![calendar]
    };
    files.merge_calendars(primary("Home")).await.unwrap();
    files
        .for_slot(&work)
        .merge_calendars(primary("Work"))
        .await
        .unwrap();
    let app = Arc::new(
        AppState::builder()
            .google_calendar(Arc::new(GoogleCalendarHandle::new(None, tokens, files)))
            .build(),
    );

    let state = get_state(State(app.clone())).await.0;
    let accounts: Vec<&str> = state.iter().map(|s| s.account_id()).collect();
    assert_eq!(accounts, vec!["default", work.id()]);
    let calendars = list_calendars(State(app.clone())).await.unwrap().0;
    assert_eq!(calendars.len(), 2);
    assert_ne!(calendars[0].id, calendars[1].id);

    pause_account(State(app.clone()), Path(work.id().to_owned()))
        .await
        .unwrap();
    let state = get_state(State(app.clone())).await.0;
    assert_eq!(state.len(), 2, "a paused account stays connected");
    assert!(!state[0].paused && state[1].paused);
    resume_account(State(app.clone()), Path(work.id().to_owned()))
        .await
        .unwrap();
    assert!(!get_state(State(app.clone())).await.0[1].paused);
    assert!(pause_account(State(app.clone()), Path("../etc".to_owned()))
        .await
        .is_err());

    disconnect_account(State(app.clone()), Path(work.id().to_owned()))
        .await
        .unwrap();
    let state = get_state(State(app.clone())).await.0;
    assert_eq!(state.len(), 1);
    assert_eq!(state[0].email(), Some("home@example.com"));
    assert_eq!(list_calendars(State(app.clone())).await.unwrap().0.len(), 1);
    assert!(matches!(
        disconnect_account(State(app.clone()), Path(work.id().to_owned())).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        disconnect_account(State(app), Path("../etc".to_owned())).await,
        Err(AppError::NotFound(_))
    ));
}

#[tokio::test]
async fn oauth_start_needs_configuration_with_or_without_a_body() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let state = hermetic_state(tmp.path());
    assert!(matches!(
        oauth_start(State(state.clone()), None).await,
        Err(AppError::BadRequest(_))
    ));
    assert!(matches!(
        oauth_start(
            State(state),
            Some(Json(StartOAuthRequest {
                login_hint: Some("me@example.com".into())
            }))
        )
        .await,
        Err(AppError::BadRequest(_))
    ));
}

#[tokio::test]
async fn patching_an_unknown_calendar_is_not_found() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let result = patch_calendar(
        State(hermetic_state(tmp.path())),
        axum::extract::Path("missing".to_string()),
        Json(PatchCalendarRequest { sync_enabled: true }),
    )
    .await;
    assert!(matches!(result, Err(AppError::NotFound(_))), "{result:?}");
}

#[tokio::test]
async fn corrupt_calendar_list_is_a_server_error_not_an_empty_list() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(tmp.path().join("calendars.json"), b"oops").unwrap();
    let state = hermetic_state(tmp.path());
    assert!(matches!(
        list_calendars(State(state.clone())).await,
        Err(AppError::Internal { .. })
    ));
    assert!(matches!(
        patch_calendar(
            State(state),
            axum::extract::Path("one".to_string()),
            Json(PatchCalendarRequest { sync_enabled: true }),
        )
        .await,
        Err(AppError::Internal { .. })
    ));
    assert_eq!(
        std::fs::read(tmp.path().join("calendars.json")).unwrap(),
        b"oops"
    );
}
