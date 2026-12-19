use super::*;
use bruhs_models::EventSource;

fn calendar(id: &str, sync_enabled: bool) -> Calendar {
    Calendar {
        id: id.into(),
        source: EventSource::Google,
        provider_id: Some(format!("{id}@group.calendar.google.com")),
        name: id.into(),
        color: None,
        sync_enabled,
        primary: false,
        last_synced_at: None,
        account: None,
    }
}

#[test]
fn encoded_ids_are_lossless_and_case_safe() {
    assert_eq!(encoded_calendar_id("primary"), "7072696d617279");
    // Collided under the old scheme ("a_b" for both).
    assert_ne!(encoded_calendar_id("a.b"), encoded_calendar_id("a_b"));
    // Would collide on a case-insensitive filesystem if kept verbatim.
    assert_ne!(
        encoded_calendar_id("Primary").to_lowercase(),
        encoded_calendar_id("primary").to_lowercase()
    );
    assert!(encoded_calendar_id("x/../y")
        .chars()
        .all(|c| c.is_ascii_hexdigit()));
}

#[tokio::test]
async fn missing_cursor_is_default() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    assert_eq!(
        files.load_cursor("primary").await.unwrap(),
        SyncCursor::default()
    );
}

#[tokio::test]
async fn cursor_round_trips_and_ids_do_not_collide() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    let a = SyncCursor {
        sync_token: Some("tok-a".into()),
        last_synced_at_ms: Some(1),
        window_listed_at_ms: Some(1),
    };
    let b = SyncCursor {
        sync_token: Some("tok-b".into()),
        last_synced_at_ms: Some(2),
        window_listed_at_ms: None,
    };
    files.save_cursor("a.b", a.clone()).await.unwrap();
    files.save_cursor("a_b", b.clone()).await.unwrap();
    assert_eq!(files.load_cursor("a.b").await.unwrap(), a);
    assert_eq!(files.load_cursor("a_b").await.unwrap(), b);
    // No temp files are left behind.
    let leftovers: Vec<_> = std::fs::read_dir(tmp.path().join(CURSORS_DIR))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn legacy_cursor_file_is_read_when_the_new_one_is_missing() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let cursors = tmp.path().join(CURSORS_DIR);
    std::fs::create_dir_all(&cursors).unwrap();
    // Shape and name written by older builds.
    std::fs::write(
        cursors.join("xyz_group_calendar_google_com.json"),
        r#"{ "sync_token": "old-tok", "last_synced_at_ms": 5 }"#,
    )
    .unwrap();
    let files = CalendarFiles::at(tmp.path());
    let id = "xyz@group.calendar.google.com";
    let got = files.load_cursor(id).await.unwrap();
    assert_eq!(got.sync_token.as_deref(), Some("old-tok"));

    // Once saved under the new name, the new file wins.
    files
        .save_cursor(
            id,
            SyncCursor {
                sync_token: Some("new-tok".into()),
                last_synced_at_ms: Some(6),
                window_listed_at_ms: None,
            },
        )
        .await
        .unwrap();
    let got = files.load_cursor(id).await.unwrap();
    assert_eq!(got.sync_token.as_deref(), Some("new-tok"));
}

#[tokio::test]
async fn calendars_round_trip_and_toggle() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    assert!(files.load_calendars().await.unwrap().is_empty());
    files
        .merge_calendars(|_| vec![calendar("one", true), calendar("two", false)])
        .await
        .unwrap();
    let updated = files.set_sync_enabled("two", true).await.unwrap().unwrap();
    assert!(updated.iter().all(|c| c.sync_enabled));
    assert!(files
        .set_sync_enabled("nope", true)
        .await
        .unwrap()
        .is_none());
    assert_eq!(files.load_calendars().await.unwrap(), updated);
}

/// A corrupt list used to read as `[]`, and the next save then replaced
/// the user's toggles with defaults.
#[tokio::test]
async fn corrupt_calendar_list_is_an_error_and_is_not_overwritten() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let path = tmp.path().join(CALENDARS_FILENAME);
    std::fs::write(&path, b"{ not json").unwrap();
    let files = CalendarFiles::at(tmp.path());

    assert!(matches!(
        files.load_calendars().await,
        Err(CursorError::Corrupt { .. })
    ));
    assert!(matches!(
        files.set_sync_enabled("one", true).await,
        Err(CursorError::Corrupt { .. })
    ));
    let merged = files
        .merge_calendars(|existing| {
            assert!(existing.is_empty());
            vec![calendar("fresh", true)]
        })
        .await;
    assert!(matches!(merged, Err(CursorError::Corrupt { .. })));
    assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
}

/// Concurrent toggles must not lose each other's writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_toggles_are_serialized() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    let ids: Vec<String> = (0..16).map(|i| format!("cal-{i}")).collect();
    let initial: Vec<Calendar> = ids.iter().map(|id| calendar(id, false)).collect();
    files.merge_calendars(move |_| initial).await.unwrap();

    let tasks: Vec<_> = ids
        .iter()
        .map(|id| {
            let files = files.clone();
            let id = id.clone();
            tokio::spawn(async move { files.set_sync_enabled(&id, true).await })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    let list = files.load_calendars().await.unwrap();
    assert!(list.iter().all(|c| c.sync_enabled), "{list:?}");
}

#[tokio::test]
async fn unresolvable_location_is_an_error() {
    let files = CalendarFiles::rooted(None);
    assert!(matches!(
        files.load_calendars().await,
        Err(CursorError::NoDataDir)
    ));
    assert!(matches!(
        files.for_slot(&AccountSlot::Legacy).load_accounts().await,
        Err(CursorError::NoDataDir)
    ));
}

fn record(key: &str, email: &str) -> AccountRecord {
    AccountRecord {
        key: key.into(),
        subject: format!("sub-{key}"),
        email: Some(email.into()),
    }
}

/// Two accounts both have a "primary" calendar; their cursors and lists
/// live in their own directories and never collide with the legacy
/// account's files at the root.
#[tokio::test]
async fn accounts_keep_their_own_state_beside_the_legacy_slot() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let legacy = CalendarFiles::at(tmp.path());
    let other = legacy.for_slot(&AccountSlot::Account("0123456789abcdef".into()));
    let cursor = |token: &str| SyncCursor {
        sync_token: Some(token.into()),
        ..SyncCursor::default()
    };
    legacy
        .save_cursor("primary", cursor("legacy"))
        .await
        .unwrap();
    other.save_cursor("primary", cursor("other")).await.unwrap();
    legacy
        .merge_calendars(|_| vec![calendar("home", true)])
        .await
        .unwrap();
    other
        .merge_calendars(|_| vec![calendar("work", true)])
        .await
        .unwrap();
    assert_eq!(
        legacy
            .load_cursor("primary")
            .await
            .unwrap()
            .sync_token
            .as_deref(),
        Some("legacy")
    );
    assert_eq!(
        other
            .load_cursor("primary")
            .await
            .unwrap()
            .sync_token
            .as_deref(),
        Some("other")
    );
    assert_eq!(legacy.load_calendars().await.unwrap()[0].id, "home");
    assert_eq!(other.load_calendars().await.unwrap()[0].id, "work");
    assert!(tmp
        .path()
        .join("accounts/0123456789abcdef/calendars.json")
        .is_file());

    // Clearing the legacy slot leaves the other account's state.
    legacy.clear_slot(&AccountSlot::Legacy).await.unwrap();
    assert!(legacy.load_calendars().await.unwrap().is_empty());
    assert_eq!(
        legacy.load_cursor("primary").await.unwrap(),
        SyncCursor::default()
    );
    assert_eq!(other.load_calendars().await.unwrap().len(), 1);
    // Clearing the other account removes its directory only.
    other
        .clear_slot(&AccountSlot::Account("0123456789abcdef".into()))
        .await
        .unwrap();
    assert!(!tmp.path().join("accounts/0123456789abcdef").exists());
    // Clearing again is fine.
    other.clear_slot(&AccountSlot::Legacy).await.unwrap();
}

#[tokio::test]
async fn the_registry_adds_updates_and_removes_rows() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    assert!(files.load_accounts().await.unwrap().is_empty());
    files
        .upsert_account(record("aaaaaaaaaaaaaaaa", "a@x.y"))
        .await
        .unwrap();
    files
        .upsert_account(record("bbbbbbbbbbbbbbbb", "b@x.y"))
        .await
        .unwrap();
    files
        .upsert_account(record("aaaaaaaaaaaaaaaa", "a2@x.y"))
        .await
        .unwrap();
    let rows = files.load_accounts().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].email.as_deref(), Some("a2@x.y"));
    assert!(files.remove_account("aaaaaaaaaaaaaaaa").await.unwrap());
    assert!(!files.remove_account("aaaaaaaaaaaaaaaa").await.unwrap());
    assert_eq!(files.load_accounts().await.unwrap().len(), 1);
}
