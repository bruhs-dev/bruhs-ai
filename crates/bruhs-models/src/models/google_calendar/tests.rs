use super::*;
use crate::models::attendee::EventSource;

#[test]
fn stream_handshake_is_a_valid_noop_event() {
    let event: CalendarSyncEvent =
        serde_json::from_str(r#"{"kind":"stream_opened"}"#).expect("handshake");
    assert_eq!(event, CalendarSyncEvent::StreamOpened);
}

#[test]
fn default_is_disconnected() {
    let s = GoogleCalendarSyncState::default();
    assert!(!s.is_connected());
    assert!(s.email().is_none());
    assert!(s.calendars.is_empty());
}

#[test]
fn sync_state_keeps_its_flat_wire_shape() {
    let state = GoogleCalendarSyncState {
        last_synced_at: Some(5),
        ..GoogleCalendarSyncState::connected(Some("you@example.com".into()))
    };
    assert_eq!(
        serde_json::to_value(&state).unwrap(),
        serde_json::json!({
            "connected": true,
            "email": "you@example.com",
            "last_synced_at": 5,
            "last_error": null,
            "calendars": [],
        })
    );
    assert_eq!(
        serde_json::to_value(GoogleCalendarSyncState::default()).unwrap(),
        serde_json::json!({
            "connected": false,
            "email": null,
            "last_synced_at": null,
            "last_error": null,
            "calendars": [],
        })
    );
}

#[test]
fn old_sync_state_shapes_still_read() {
    // What the server has always sent (no `calendars`).
    let old: GoogleCalendarSyncState = serde_json::from_str(
        r#"{"connected":true,"email":"a@b.c","last_synced_at":7,"last_error":"boom"}"#,
    )
    .unwrap();
    assert_eq!(old.email(), Some("a@b.c"));
    assert_eq!(old.last_synced_at, Some(7));
    assert_eq!(old.last_error.as_deref(), Some("boom"));
    // A disconnected object naming an account: the account is dropped,
    // the sync fields are kept.
    let stale: GoogleCalendarSyncState = serde_json::from_str(
        r#"{"connected":false,"email":"a@b.c","last_synced_at":7,"last_error":null}"#,
    )
    .unwrap();
    assert_eq!(stale.connection, GoogleConnection::Disconnected);
    assert_eq!(stale.email(), None);
    assert_eq!(stale.last_synced_at, Some(7));
    assert_eq!(
        serde_json::from_str::<GoogleCalendarSyncState>("{}").unwrap(),
        GoogleCalendarSyncState::default()
    );
}

#[test]
fn sync_state_roundtrip() {
    let s = GoogleCalendarSyncState {
        account: Some("0123456789abcdef".into()),
        connection: GoogleConnection::Connected {
            email: Some("you@example.com".into()),
        },
        last_synced_at: Some(1_700_000_000_000),
        last_error: None,
        calendars: vec![Calendar {
            id: "cal-1".into(),
            source: EventSource::Google,
            provider_id: Some("primary".into()),
            name: "Bryant".into(),
            color: None,
            sync_enabled: true,
            primary: true,
            last_synced_at: Some(1_700_000_000_000),
            account: Some("0123456789abcdef".into()),
        }],
        paused: false,
    };
    let json = serde_json::to_string(&s).unwrap();
    assert!(!json.contains("paused"), "a running account omits it");
    let back: GoogleCalendarSyncState = serde_json::from_str(&json).unwrap();
    assert_eq!(s, back);
    let paused = GoogleCalendarSyncState { paused: true, ..s };
    let json = serde_json::to_string(&paused).unwrap();
    assert!(json.contains("\"paused\":true"), "{json}");
    let back: GoogleCalendarSyncState = serde_json::from_str(&json).unwrap();
    assert_eq!(paused, back);
}

#[test]
fn sync_event_variants_serialize_with_kind_tag() {
    let e = CalendarSyncEvent::SyncStarted {
        at_ms: 1.0,
        account: None,
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"sync_started\""));

    let e = CalendarSyncEvent::EventDeleted {
        google_event_id: "abc".into(),
        calendar_id: None,
    };
    let json = serde_json::to_string(&e).unwrap();
    assert!(json.contains("\"kind\":\"event_deleted\""));
    assert!(json.contains("\"google_event_id\":\"abc\""));

    let e = CalendarSyncEvent::Disconnected { account: None };
    let json = serde_json::to_string(&e).unwrap();
    assert_eq!(json, "{\"kind\":\"disconnected\"}");
}

#[test]
fn a_failed_sync_keeps_the_last_completed_sync_time() {
    let mut state = GoogleCalendarSyncState::connected(None);
    assert!(state.apply_status(&CalendarSyncEvent::SyncStarted {
        at_ms: 90.0,
        account: None,
    }));
    assert!(state.apply_status(&CalendarSyncEvent::SyncCompleted {
        at_ms: 100.0,
        upserted: 1,
        deleted: 0,
        account: None,
    }));
    assert_eq!(state.last_synced_at, Some(100));
    assert!(state.apply_status(&CalendarSyncEvent::SyncFailed {
        at_ms: 400.0,
        message: "events.list (primary): offline".into(),
        account: None,
    }));
    assert_eq!(state.last_synced_at, Some(100), "a failure is not a sync");
    assert_eq!(
        state.last_error.as_deref(),
        Some("events.list (primary): offline")
    );
    assert!(state.is_connected());
    // Reconnecting: the next attempt clears the error, success advances.
    state.apply_status(&CalendarSyncEvent::SyncStarted {
        at_ms: 500.0,
        account: None,
    });
    assert_eq!(state.last_error, None);
    state.apply_status(&CalendarSyncEvent::SyncCompleted {
        at_ms: 500.0,
        upserted: 0,
        deleted: 0,
        account: None,
    });
    assert_eq!(state.last_synced_at, Some(500));
    assert!(!state.apply_status(&CalendarSyncEvent::EventDeleted {
        google_event_id: "g".into(),
        calendar_id: None,
    }));
    state.apply_status(&CalendarSyncEvent::Disconnected { account: None });
    assert_eq!(state, GoogleCalendarSyncState::default());
}

/// Frames an older server sent carry no account and no calendar.
#[test]
fn old_sync_frames_still_read() {
    let deleted: CalendarSyncEvent =
        serde_json::from_str(r#"{"kind":"event_deleted","google_event_id":"g1"}"#).unwrap();
    assert_eq!(
        deleted,
        CalendarSyncEvent::EventDeleted {
            google_event_id: "g1".into(),
            calendar_id: None,
        }
    );
    let gone: CalendarSyncEvent = serde_json::from_str(r#"{"kind":"disconnected"}"#).unwrap();
    assert_eq!(gone, CalendarSyncEvent::Disconnected { account: None });
    let refreshed: CalendarSyncEvent =
        serde_json::from_str(r#"{"kind":"calendars_refreshed","calendars":[]}"#).unwrap();
    assert_eq!(refreshed.account(), None);
    let completed: CalendarSyncEvent =
        serde_json::from_str(r#"{"kind":"sync_completed","at_ms":1.0,"upserted":0,"deleted":0}"#)
            .unwrap();
    assert_eq!(completed.account(), None);
    // A state without an account is the legacy account's.
    let state: GoogleCalendarSyncState =
        serde_json::from_str(r#"{"connected":true,"email":"a@b.c"}"#).unwrap();
    assert_eq!(state.account_id(), LEGACY_GOOGLE_ACCOUNT);
}

#[test]
fn a_status_frame_applies_only_to_its_own_account() {
    let mut work = GoogleCalendarSyncState::connected(Some("w@x.y".into())).with_account("aa");
    let mut home = GoogleCalendarSyncState::connected(Some("h@x.y".into()));
    let failed = CalendarSyncEvent::SyncFailed {
        at_ms: 5.0,
        message: "offline".into(),
        account: Some("aa".into()),
    };
    assert!(work.apply_status(&failed));
    assert!(home.apply_status(&failed), "still a status frame");
    assert_eq!(work.last_error.as_deref(), Some("offline"));
    assert_eq!(home.last_error, None);

    let legacy_done = CalendarSyncEvent::SyncCompleted {
        at_ms: 9.0,
        upserted: 0,
        deleted: 0,
        account: Some(LEGACY_GOOGLE_ACCOUNT.into()),
    };
    home.apply_status(&legacy_done);
    work.apply_status(&legacy_done);
    assert_eq!(home.last_synced_at, Some(9));
    assert_eq!(work.last_synced_at, None);

    // An account-less frame (an older server's) is about every account.
    let all = CalendarSyncEvent::SyncStarted {
        at_ms: 10.0,
        account: None,
    };
    work.apply_status(&all);
    assert_eq!(work.last_error, None);

    work.apply_status(&CalendarSyncEvent::Disconnected {
        account: Some("bb".into()),
    });
    assert!(work.is_connected(), "another account's disconnect");
    work.apply_status(&CalendarSyncEvent::Disconnected {
        account: Some("aa".into()),
    });
    assert!(!work.is_connected());
    assert!(home.is_connected());
}

#[test]
fn sync_state_with_an_account_names_it_on_the_wire() {
    let state = GoogleCalendarSyncState::connected(None).with_account("0123456789abcdef");
    let value = serde_json::to_value(&state).unwrap();
    assert_eq!(value["account"], "0123456789abcdef");
    let back: GoogleCalendarSyncState = serde_json::from_value(value).unwrap();
    assert_eq!(back, state);
}

#[test]
fn sync_event_roundtrip_for_completed() {
    let e = CalendarSyncEvent::SyncCompleted {
        at_ms: 100.0,
        upserted: 7,
        deleted: 1,
        account: Some("0123456789abcdef".into()),
    };
    let json = serde_json::to_string(&e).unwrap();
    let back: CalendarSyncEvent = serde_json::from_str(&json).unwrap();
    assert_eq!(e, back);
}
